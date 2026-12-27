//! bash startup files (`/etc/profile`, `~/.profile`, `~/.bashrc` ...): the simple
//! assignments in them, without running anything (spec §7.2).
//!
//! What is read: `NAME=value`, `NAME+=value`, `export NAME=value ...`, `export NAME`,
//! `unset NAME`, `declare -x NAME=value`, `set -a`, with bash's quoting, `$` references and `~`. A line at the top level
//! is certain; inside `if`, `case`, a loop, a function or after `&&`/`||` it is not
//! (whether it runs isn't known). Subshells, pipelines and `NAME=value command` don't
//! change the shell's own environment, so they are skipped. A line that reads another
//! file (`. file`, `source file`) becomes a [`Statement::Source`]: whether that file is
//! followed is the collector's to say ([`source_path`] gives its path when known).
//! `return` is either a recognised interactive check, decided later by the context, or
//! a plain [`Statement::Return`] (spec §7.2).
//!
//! Two passes: [`lex`] cuts the text into words and operators, keeping each word as
//! written; then the words are read as commands, and only the values of assignments
//! are parsed into [`Word`]s.

use std::collections::{BTreeSet, HashMap};

use super::word::{self, Part, Word};
use super::{Branches, Parsed, Statement, ignored};
use crate::model::{Condition, Consequence, FileNote, LineNote, LineProblem};
use crate::path_folders::{LOAD, LOAD_SETTLED};

/// The path a `. file` line reads, when it is fully known: written out, or built only
/// from `$HOME` and `~` (spec §7.2), given the account's home folder. `None` when it
/// needs anything else (another variable, `$(…)`), is relative (bash would search the
/// `PATH`), or is a pattern.
pub fn source_path(written: &[u8], home: &[u8]) -> Option<Vec<u8>> {
    let expanded =
        parse_word(written, false).expand(&|name| (name == b"HOME").then(|| home.to_vec()));
    let pattern = expanded
        .value
        .iter()
        .any(|b| matches!(b, b'*' | b'?' | b'['));
    let known = expanded.unknown.is_empty() && expanded.value.starts_with(b"/") && !pattern;
    known.then_some(expanded.value)
}

pub fn parse(text: &[u8]) -> Parsed {
    // The app's own line in `~/.profile` checks for a file only the app writes: whether it
    // is there is found by reading it, not left as a doubt (spec §10, Your `PATH` folders).
    let lines: Vec<&[u8]> = text
        .split(|&b| b == b'\n')
        .map(|line| match line.trim_ascii() == LOAD.as_bytes() {
            true => LOAD_SETTLED.as_bytes(),
            false => line,
        })
        .collect();
    let (tokens, mut notes) = lex(&lines.join(&b'\n'));
    // The line where the reading stopped, if it did.
    let cut_at = notes.iter().find_map(|note| match note {
        FileNote::Line {
            line,
            note:
                LineNote::Ignored {
                    consequence: Consequence::RestOfFileLeftOut,
                    ..
                },
        } => Some(*line),
        _ => None,
    });
    let mut reader = Reader::default();
    for token in tokens {
        reader.token(token);
    }
    reader.end_command(None);
    notes.append(&mut reader.notes);
    // A block still open at the end would swallow a line added there.
    let open = (!reader.blocks.is_empty()).then_some(reader.outer_line);
    Parsed {
        statements: reader.statements,
        notes,
        shared_lines: reader.shared_lines,
        stops_at: reader.stops_at.or(open).or(cut_at),
        interactive_from: reader.interactive_from,
    }
}

// ---------------------------------------------------------------------------------
// Pass 1: words and operators.

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// A word as written (quotes and all), and the line it starts on.
    Word(Vec<u8>, u32),
    Op(Op),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    /// `;` or a newline.
    Separator,
    /// `;;`, ending a `case` branch.
    CaseEnd,
    /// `&&`.
    And,
    /// `||`.
    Or,
    Pipe,
    /// `&`.
    Background,
    OpenParen,
    CloseParen,
    /// `()`, after a function's name.
    FunctionParens,
    /// `<`, `>`, `>>` ... The next word is its target.
    Redirect,
}

/// Cuts `text` into tokens. Stops at a quote or bracket that never closes, with a note.
fn lex(text: &[u8]) -> (Vec<Token>, Vec<FileNote>) {
    let mut tokens = Vec::new();
    let mut notes = Vec::new();
    let mut line: u32 = 1;
    // Here-documents (`<<EOF`) whose bodies start after the current line:
    // (delimiter, strip leading tabs).
    let mut heredocs: Vec<(Vec<u8>, bool)> = Vec::new();
    // The line of the first one, for the note when it never ends.
    let mut heredoc_line = 1;
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let (token, used) = match rest {
            [b' ' | b'\t' | b'\r', ..] => (None, 1),
            [b'\\', b'\n', ..] => {
                line += 1;
                (None, 2)
            }
            [b'\n', ..] => {
                line += 1;
                let mut used = 1;
                // Skip any here-document bodies: they are data, not commands.
                for (delimiter, strip_tabs) in heredocs.drain(..) {
                    let (body, lines, ended) = heredoc_body(&rest[used..], &delimiter, strip_tabs);
                    if !ended {
                        notes.push(ignored(
                            heredoc_line,
                            LineProblem::UnclosedHereDocument,
                            Consequence::RestOfFileLeftOut,
                        ));
                    }
                    used += body;
                    line += lines;
                }
                (Some(Token::Op(Op::Separator)), used)
            }
            [b'#', ..] => {
                let end = rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
                (None, end)
            }
            [b';', b';', ..] => (Some(Token::Op(Op::CaseEnd)), 2),
            [b';', ..] => (Some(Token::Op(Op::Separator)), 1),
            [b'&', b'&', ..] => (Some(Token::Op(Op::And)), 2),
            [b'|', b'|', ..] => (Some(Token::Op(Op::Or)), 2),
            [b'&', b'>', ..] => (Some(Token::Op(Op::Redirect)), 2),
            [b'&', ..] => (Some(Token::Op(Op::Background)), 1),
            [b'|', ..] => (Some(Token::Op(Op::Pipe)), 1),
            // `((n = 1 << 2))`: arithmetic, one word, so its `<<` and `|` aren't operators.
            [b'(', b'(', ..] if arithmetic_len(rest).is_some() => {
                let end = arithmetic_len(rest).unwrap_or(rest.len());
                let raw = rest[..end].to_vec();
                let start_line = line;
                line += newlines(&raw);
                (Some(Token::Word(raw, start_line)), end)
            }
            [b'(', ..] => match rest[1..].iter().position(|&b| b != b' ' && b != b'\t') {
                Some(gap) if rest[1 + gap] == b')' => {
                    (Some(Token::Op(Op::FunctionParens)), gap + 2)
                }
                _ => (Some(Token::Op(Op::OpenParen)), 1),
            },
            [b')', ..] => (Some(Token::Op(Op::CloseParen)), 1),
            [b'<', b'<', b'<', ..] => (Some(Token::Op(Op::Redirect)), 3),
            [b'<', b'<', ..] => {
                // A here-document: the next word is its delimiter, quotes removed.
                let strip_tabs = rest.get(2) == Some(&b'-');
                let start = 2 + usize::from(strip_tabs);
                let skip = rest[start..]
                    .iter()
                    .take_while(|&&b| b == b' ' || b == b'\t')
                    .count();
                let Some(end) = word_end(&rest[start + skip..]) else {
                    notes.push(unclosed(line));
                    break;
                };
                let delimiter: Vec<u8> = rest[start + skip..start + skip + end]
                    .iter()
                    .copied()
                    .filter(|b| !matches!(b, b'\'' | b'"' | b'\\'))
                    .collect();
                if heredocs.is_empty() {
                    heredoc_line = line;
                }
                heredocs.push((delimiter, strip_tabs));
                (None, start + skip + end)
            }
            [b'<' | b'>', b'>' | b'&' | b'|', ..] => (Some(Token::Op(Op::Redirect)), 2),
            [b'<' | b'>', ..] => (Some(Token::Op(Op::Redirect)), 1),
            _ => {
                let Some(end) = word_end(rest) else {
                    notes.push(unclosed(line));
                    break;
                };
                let raw = rest[..end].to_vec();
                let start_line = line;
                line += newlines(&raw);
                (Some(Token::Word(raw, start_line)), end)
            }
        };
        tokens.extend(token);
        i += used.max(1);
    }
    (tokens, notes)
}

fn unclosed(line: u32) -> FileNote {
    ignored(
        line,
        LineProblem::UnclosedQuoteOrBracket,
        Consequence::RestOfFileLeftOut,
    )
}

fn newlines(bytes: &[u8]) -> u32 {
    let count = bytes.iter().filter(|&&b| b == b'\n').count();
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// How long the `((…))` at the start of `bytes` is. `None` when it's a subshell in another
/// (`((a); b)`): its inner bracket closes before the outer one.
fn arithmetic_len(bytes: &[u8]) -> Option<usize> {
    let inside = matching_paren(&bytes[2..])?;
    (bytes.get(2 + inside + 1) == Some(&b')')).then_some(inside + 4)
}

/// How far a here-document body runs, up to and including its delimiter line, how many
/// lines that is, and whether the delimiter came. Runs to the end if it never does.
fn heredoc_body(text: &[u8], delimiter: &[u8], strip_tabs: bool) -> (usize, u32, bool) {
    let mut used = 0;
    let mut lines = 0;
    for raw in text.split_inclusive(|&b| b == b'\n') {
        used += raw.len();
        lines += 1;
        let mut content = raw.strip_suffix(b"\n").unwrap_or(raw);
        if strip_tabs {
            let tabs = content.iter().take_while(|&&b| b == b'\t').count();
            content = &content[tabs..];
        }
        if content == delimiter {
            // The delimiter line's newline ends the here-document; leave it for the
            // lexer, which counts it as the separator after the command.
            if raw.ends_with(b"\n") {
                used -= 1;
                lines -= 1;
            }
            return (used, lines, true);
        }
    }
    (used, lines, false)
}

/// Where the word at the start of `bytes` ends: at unquoted space or an operator.
/// `None` if a quote, `$(`, `${` or backtick never closes.
fn word_end(bytes: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b' ' | b'\t' | b'\r' | b'\n' | b';' | b'&' | b'|' | b'<' | b'>' | b')' => break,
            // `NAME=(a b)`: an array, kept as part of the word.
            b'(' if i > 0 && bytes[i - 1] == b'=' => i += matching_paren(&bytes[i + 1..])? + 2,
            b'(' => break,
            b'\\' => i += 2,
            b'\'' => i += closing(&bytes[i + 1..], b'\'')? + 2,
            b'"' => i += closing_double(&bytes[i + 1..])? + 2,
            b'`' => i += closing(&bytes[i + 1..], b'`')? + 2,
            b'$' => i += dollar_len(&bytes[i..])?,
            _ => i += 1,
        }
    }
    Some(i.min(bytes.len()))
}

/// The length of the `$` expression at the start of `bytes` (at least 1). `None` if it
/// never closes.
fn dollar_len(bytes: &[u8]) -> Option<usize> {
    match bytes {
        [b'$', b'{', after @ ..] => Some(closing_param_brace(after)? + 3),
        [b'$', b'(', after @ ..] => Some(matching_paren(after)? + 3),
        [b'$', b'\'', after @ ..] => Some(closing_escaped(after, b'\'')? + 3),
        _ => Some(1),
    }
}

/// Where the `}` closing a `${` is, given the bytes after the `{`. bash closes at the
/// first `}` that isn't escaped, quoted, or inside a nested `${…}`, `$(…)` or backticks;
/// a bare `{` doesn't nest (`${X%%[<{]*}`), and single quotes count as quotes even
/// inside `"…"` (both checked against bash 5.2, 2026-12-13). `environment.d` has its own
/// rules (`word::closing_brace`).
fn closing_param_brace(bytes: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'}' => return Some(i),
            b'\\' => i += 2,
            b'\'' => i += closing(&bytes[i + 1..], b'\'')? + 2,
            b'"' => i += closing_double(&bytes[i + 1..])? + 2,
            b'`' => i += closing(&bytes[i + 1..], b'`')? + 2,
            b'$' => i += dollar_len(&bytes[i..])?,
            _ => i += 1,
        }
    }
    None
}

/// Where `quote` next appears (a backtick may be escaped; a single quote can't be).
fn closing(bytes: &[u8], quote: u8) -> Option<usize> {
    match quote {
        b'`' => closing_escaped(bytes, quote),
        _ => bytes.iter().position(|&b| b == quote),
    }
}

/// Where `quote` next appears without a `\` before it: a backtick, or the end of `$'…'`.
fn closing_escaped(bytes: &[u8], quote: u8) -> Option<usize> {
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b if b == quote => return Some(i),
            _ => i += 1,
        }
    }
    None
}

/// Where a double-quoted string ends, given the bytes after its opening `"`.
fn closing_double(bytes: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Some(i),
            // `$'` starts nothing inside `"…"`: both are plain characters there.
            b'$' if bytes.get(i + 1) == Some(&b'\'') => i += 1,
            b'$' => i += dollar_len(&bytes[i..])?,
            b'`' => i += closing(&bytes[i + 1..], b'`')? + 2,
            _ => i += 1,
        }
    }
    None
}

/// Where the `)` matching an already-opened `(` is, skipping quotes and nested ones.
fn matching_paren(bytes: &[u8]) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'\'' => i += closing(&bytes[i + 1..], b'\'')? + 1,
            b'"' => i += closing_double(&bytes[i + 1..])? + 1,
            b'(' => depth += 1,
            b')' if depth == 0 => return Some(i),
            b')' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    None
}

// ---------------------------------------------------------------------------------
// Pass 2: commands.

// Not `Copy`: a `for` loop's list owns its words.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Block {
    /// `if` ... `fi`. `check`: where its [`Statement::FolderCheck`] or
    /// [`Statement::ListCheck`] is among the statements being written (the file's, or a
    /// function body's), so an `elif` can take it back out: a chain with an `elif` isn't
    /// decided (spec §7.2), nor is a list check's with an `else`.
    If { check: Option<usize> },
    /// `for`, `while`, `until`, `select` ... `done`. For `for NAME in WORDS`, the name
    /// and the words as written.
    Loop(Option<(Vec<u8>, Vec<Vec<u8>>)>),
    /// `case` ... `esac`.
    Case,
    /// `{` ... `}`, a group of commands (not a function's body).
    Brace,
    /// `{` ... `}` after `name()` or `function name`: a function's body, which runs where
    /// the function is called, not here (spec §7.2).
    Function(Vec<u8>),
    /// `(` ... `)`: runs in a copy of the shell, so nothing set inside lasts.
    Subshell,
}

impl Block {
    /// What a line inside this block depends on to run. `None` for a subshell, whose
    /// lines are dropped anyway (nothing set there lasts).
    fn condition(&self) -> Option<Condition> {
        match self {
            Block::If { .. } => Some(Condition::If),
            Block::Loop(_) => Some(Condition::Loop),
            Block::Case => Some(Condition::Case),
            Block::Brace => Some(Condition::Braces),
            // Never reached: the search for a condition stops at a function's body.
            Block::Function(_) => None,
            Block::Subshell => None,
        }
    }
}

/// What a `case` block has shown so far, to recognise the interactive check
/// `case $- in *i*) ;; *) return;; esac`.
#[derive(Default)]
struct CaseSeen {
    /// The `case` is on `$-`, the shell's option letters (`i`: interactive).
    on_options: bool,
    /// A `*i*)` branch came earlier.
    interactive_branch: bool,
    /// The current branch's pattern.
    pattern: Vec<u8>,
}

/// The first half of a list check, `if test -n "${NAME##*X}" &&`, until its second half
/// (spec §7.2).
struct HalfListCheck {
    line: u32,
    name: Vec<u8>,
    /// `X`, as written.
    entry: Vec<u8>,
    outer: Option<Condition>,
}

/// Reads tokens one by one, gathering each command's words until an operator ends it.
#[derive(Default)]
struct Reader {
    statements: Vec<Statement>,
    /// The functions defined so far, by name: their bodies, to run where they are
    /// called. A later definition replaces an earlier one, as in bash.
    functions: HashMap<Vec<u8>, Vec<Item>>,
    /// The bodies being read, innermost last (a function may define another).
    bodies: Vec<Body>,
    /// A function's name, from `name()` or `function name`, until its `{`.
    pending_function: Option<Vec<u8>>,
    notes: Vec<FileNote>,
    blocks: Vec<Block>,
    /// One for each `Block::Case` in `blocks`, innermost last.
    cases: Vec<CaseSeen>,
    words: Vec<(Vec<u8>, u32)>,
    /// The previous command's words, to recognise `[ -z "$PS1" ] && return`.
    last_words: Vec<Vec<u8>>,
    /// The previous command was the first half of a list check.
    half_list_check: Option<HalfListCheck>,
    /// The operator that ended the previous command.
    previous: Option<Op>,
    /// The next word is a redirection's target, not part of the command.
    skip_next_word: bool,
    /// Where the command being read starts, or the outermost block (or `&&` chain) it's in.
    outer_line: u32,
    /// The lines a command has been on so far.
    used_lines: BTreeSet<u32>,
    /// These three as in [`Parsed`].
    shared_lines: BTreeSet<u32>,
    stops_at: Option<u32>,
    interactive_from: Option<u32>,
}

/// How many calls deep a function's body is run (spec §7.2: the sourced files' limit).
const MAX_CALL_DEPTH: usize = 3;

/// One line of a function's body, kept until the function is called.
#[derive(Debug, Clone)]
enum Item {
    Statement(Statement),
    /// A call to another function: which one is looked up when this body runs, as bash
    /// does.
    Call {
        name: Vec<u8>,
        may_not_run: Option<Condition>,
    },
}

/// A function's body while it is read.
#[derive(Default)]
struct Body {
    items: Vec<Item>,
    /// A `return` that always runs came: the lines after it never run.
    ended: bool,
    /// A `return` inside a block came: the lines after it may not run.
    after_return: Option<Condition>,
}

impl Reader {
    fn token(&mut self, token: Token) {
        match token {
            Token::Word(raw, line) => {
                if self.skip_next_word {
                    self.skip_next_word = false;
                    return;
                }
                // `case WORD in` ends the header even on one line (`case $- in *i*) ...`),
                // so the block is open before the first pattern's `)`.
                let ends_case_header = raw == b"in"
                    && matches!(self.words.as_slice(), [(first, _), _] if first == b"case");
                self.words.push((raw, line));
                if ends_case_header {
                    self.end_command(Some(Op::Separator));
                }
            }
            Token::Op(Op::Redirect) => self.skip_next_word = true,
            Token::Op(Op::FunctionParens) => {
                // `name()`: a function's header. Its body (`{ ... }`) follows.
                self.pending_function = self.words.pop().map(|(name, _)| name);
                self.words.clear();
            }
            Token::Op(Op::OpenParen) => {
                if self.words.is_empty() && self.blocks.last() != Some(&Block::Case) {
                    self.blocks.push(Block::Subshell);
                }
            }
            Token::Op(Op::CloseParen) => {
                if self.blocks.last() == Some(&Block::Case) {
                    // `pattern)` in a `case`: the pattern isn't a command.
                    let pattern: Vec<Vec<u8>> = self.words.drain(..).map(|(raw, _)| raw).collect();
                    if let Some(seen) = self.cases.last_mut() {
                        seen.pattern = pattern.join(&b' ');
                        if seen.on_options && seen.pattern == b"*i*" {
                            seen.interactive_branch = true;
                        }
                    }
                    // The `|` in `a|b)` isn't a pipe: the arm's first command stands alone.
                    self.previous = Some(Op::Separator);
                    // Each pattern starts the next arm (the first ends an empty one).
                    self.emit(Statement::Branches(Branches::Next));
                } else {
                    self.end_command(Some(Op::CloseParen));
                    if self.blocks.last() == Some(&Block::Subshell) {
                        self.blocks.pop();
                    }
                }
            }
            Token::Op(op) => self.end_command(Some(op)),
        }
    }

    /// Reads the gathered words as one command, ended by `op` (`None` at the end of
    /// the file).
    fn end_command(&mut self, op: Option<Op>) {
        if self.words.is_empty()
            && op == Some(Op::Separator)
            && matches!(self.previous, Some(Op::And | Op::Or | Op::Pipe))
        {
            // The line ended after `&&`, `||` or `|`: the command is on the next one.
            return;
        }
        let words = std::mem::take(&mut self.words);
        let previous = self.previous;
        self.previous = op;

        self.note_lines(&words, previous);

        // `take`: a half that isn't followed at once by the other is dropped.
        if let Some(half) = self.half_list_check.take() {
            self.finish_list_check(half, &words);
        }
        let words = self.strip_reserved(words);
        // `take` leaves an empty list behind; this command's words go in its place.
        let previous_words = std::mem::take(&mut self.last_words);
        self.last_words = words.iter().map(|(raw, _)| raw.clone()).collect();
        let Some((first, line)) = words.first() else {
            return;
        };
        let line = *line;

        // Commands in a pipeline or in the background run in a copy of the shell.
        let in_copy = matches!(op, Some(Op::Pipe | Op::Background))
            || previous == Some(Op::Pipe)
            || self.blocks.contains(&Block::Subshell);
        // The innermost block decides; outside any, `&&` or `||` before the command.
        // Inside a function's body, only the blocks inside it count: the body runs where
        // it's called, with the call's own doubts.
        let may_not_run = self
            .blocks
            .iter()
            .rev()
            .take_while(|block| !matches!(block, Block::Function(_)))
            .find_map(|block| block.condition())
            .or(matches!(previous, Some(Op::And | Op::Or)).then_some(Condition::AndOr));

        let rest = &words[1..];
        // `\.` and `\export` are the same commands: the backslash only stops an alias
        // of that name taking their place (nvm's installer writes `\.`).
        let command = first.strip_prefix(b"\\").unwrap_or(first);
        match command {
            // A copy of the shell (a subshell, a pipeline) changes nothing that lasts.
            _ if in_copy => {}
            b"." | b"source" => {
                // The path as written (`~/.bashrc`). A `for` loop's variable gives the
                // loop's list instead (`/etc/profile.d/*.sh`).
                let written = rest
                    .first()
                    .map(|(raw, _)| raw.as_slice())
                    .unwrap_or_default();
                let (written, from_loop) = match self.loop_list(written) {
                    Some(list) => (list, true),
                    None => (written.to_vec(), false),
                };
                self.emit(Statement::Source {
                    written,
                    from_loop,
                    line,
                    may_not_run,
                });
            }
            b"eval" => {
                let written: Vec<&[u8]> = rest.iter().map(|(raw, _)| raw.as_slice()).collect();
                self.emit(Statement::Eval {
                    written: written.join(&b' '),
                    line,
                    may_not_run,
                });
            }
            // A function's own `return` ends the function, not the file.
            b"return" if !self.bodies.is_empty() => {
                if let Some(body) = self.bodies.last_mut() {
                    match may_not_run {
                        None => body.ended = true,
                        Some(condition) => {
                            body.after_return.get_or_insert(condition);
                        }
                    }
                }
            }
            b"return" if self.interactive_check(previous, &previous_words) => {
                self.interactive_from.get_or_insert(self.outer_line);
                self.statements.push(Statement::InteractiveCheck { line });
            }
            b"return" => {
                self.stops_at.get_or_insert(self.outer_line);
                self.statements
                    .push(Statement::Return { line, may_not_run });
            }
            // `exec` with only redirections goes on with the file.
            b"exit" | b"logout" | b"exec"
                if self.bodies.is_empty() && (command != b"exec" || runs_a_program(rest)) =>
            {
                self.stops_at.get_or_insert(self.outer_line);
            }
            b"export" => {
                let (options, args) = split_options(rest);
                match options.as_slice() {
                    b"" => self.exports(args, line, true, may_not_run),
                    // `-n` takes names out of the environment.
                    options if options.contains(&b'n') => self.export_not_read(line),
                    // `-f` is about functions, `-p` prints.
                    _ => {}
                }
            }
            b"set" => {
                if let Some(on) = export_all(rest) {
                    self.emit(Statement::ExportAll {
                        on,
                        line,
                        may_not_run,
                    });
                }
            }
            // Inside a function they make a variable of its own, unless `-g` is given.
            b"declare" | b"typeset" => {
                let (options, args) = split_options(rest);
                let exported = options.contains(&b'x');
                if !self.bodies.is_empty() && !options.contains(&b'g') {
                    return;
                }
                if options.iter().all(|option| b"xrg".contains(option)) {
                    self.exports(args, line, exported, may_not_run);
                } else if exported {
                    self.export_not_read(line);
                }
            }
            b"unset" => {
                let names = rest.iter().filter(|(raw, _)| raw.as_slice() != b"-v");
                if rest.iter().any(|(raw, _)| raw.as_slice() == b"-f") {
                    return;
                }
                for (raw, line) in names {
                    if word::is_name(raw) {
                        self.emit(Statement::Unset {
                            name: raw.clone(),
                            line: *line,
                            may_not_run,
                        });
                    }
                }
            }
            // A function: its body runs here (spec §7.2). Inside another body, the call
            // is kept for when that one runs.
            _ if self.functions.contains_key(command) || !self.bodies.is_empty() => {
                if words.iter().all(|(raw, _)| assignment_split(raw).is_some()) {
                    for (raw, line) in &words {
                        self.assignment(raw, *line, false, may_not_run);
                    }
                } else if let Some(body) = self.bodies.last_mut() {
                    if !body.ended {
                        body.items.push(Item::Call {
                            name: command.to_vec(),
                            may_not_run: may_not_run.or(body.after_return),
                        });
                    }
                } else {
                    let mut running = Vec::new();
                    let statements = self.run(command, may_not_run, &mut running);
                    self.statements.extend(statements);
                }
            }
            _ => {
                // Only assignments: they last. Assignments before a command
                // (`NAME=value command`) are for that command alone.
                if words.iter().all(|(raw, _)| assignment_split(raw).is_some()) {
                    for (raw, line) in &words {
                        self.assignment(raw, *line, false, may_not_run);
                    }
                }
            }
        }
    }

    /// Keeps [`Reader::outer_line`] and [`Reader::shared_lines`] for a command of `words`,
    /// which `previous` came before.
    fn note_lines(&mut self, words: &[(Vec<u8>, u32)], previous: Option<Op>) {
        let (Some((first, start)), Some((last, last_start))) = (words.first(), words.last()) else {
            return;
        };
        if self.blocks.is_empty() && !matches!(previous, Some(Op::And | Op::Or | Op::Pipe)) {
            self.outer_line = *start;
        }
        let end = last_start + newlines(last);
        // `A=1 B=2` or `export A=1 B=2`.
        let settings = words.len() - usize::from(assignment_split(first).is_none());
        let several = settings > 1 || end > *start;
        for line in *start..=end {
            // `insert` says whether the line was new.
            if !self.used_lines.insert(line) || several {
                self.shared_lines.insert(line);
            }
        }
    }

    /// The names and assignments given to `export` (or `declare`, `exported` when with
    /// `-x`), with a note when one can't be read.
    fn exports(
        &mut self,
        args: &[(Vec<u8>, u32)],
        command_line: u32,
        exported: bool,
        may_not_run: Option<Condition>,
    ) {
        let mut not_read = false;
        for (raw, line) in args {
            let raw = name_unquoted(raw);
            if assignment_split(&raw).is_some() {
                self.assignment(&raw, *line, exported, may_not_run);
            } else if !exported {
                // `declare NAME`: nothing is set.
            } else if word::is_name(&raw) {
                self.emit(Statement::Export {
                    name: raw,
                    line: *line,
                    may_not_run,
                });
            } else {
                not_read = true;
            }
        }
        if not_read {
            self.export_not_read(command_line);
        }
    }

    /// Notes an `export` that isn't read. Not inside a function, which may never run.
    fn export_not_read(&mut self, line: u32) {
        if self.bodies.is_empty() {
            self.notes.push(ignored(
                line,
                LineProblem::ExportNotRead,
                Consequence::MayBeMissing,
            ));
        }
    }

    /// Whether a `return` here is one of the recognised interactive checks (spec §7.2),
    /// at the top level of the file: the catch-all branch of `case $- in *i*) ;; *)`,
    /// or after `&&` following `[ -z "$PS1" ]`, `test -z "$PS1"` or `[[ $- != *i* ]]`.
    fn interactive_check(&self, previous: Option<Op>, previous_words: &[Vec<u8>]) -> bool {
        let in_case_on_options = self.blocks == [Block::Case]
            && self
                .cases
                .last()
                .is_some_and(|seen| seen.interactive_branch && seen.pattern == b"*");
        let words: Vec<&[u8]> = previous_words.iter().map(Vec::as_slice).collect();
        let after_test = self.blocks.is_empty()
            && matches!(previous, Some(Op::And | Op::Or))
            && matches!(
                words.as_slice(),
                [b"[", b"-z", b"\"$PS1\"" | b"$PS1", b"]"]
                    | [b"test", b"-z", b"\"$PS1\"" | b"$PS1"]
                    | [b"[[", b"$-" | b"\"$-\"", b"!=", b"*i*", b"]]"]
            );
        in_case_on_options || after_test
    }

    /// The list of the innermost enclosing `for` loop whose variable `word` is (`$i`,
    /// `${i}`, `"$i"`), its words joined by spaces.
    fn loop_list(&self, word: &[u8]) -> Option<Vec<u8>> {
        let word = word
            .strip_prefix(b"\"")
            .and_then(|w| w.strip_suffix(b"\""))
            .unwrap_or(word);
        let name = word.strip_prefix(b"$")?;
        let name = name
            .strip_prefix(b"{")
            .and_then(|n| n.strip_suffix(b"}"))
            .unwrap_or(name);
        // `rev()`: an inner loop with the same name hides an outer one.
        self.blocks.iter().rev().find_map(|block| match block {
            Block::Loop(Some((var, list))) if var == name => Some(list.join(&b' ')),
            _ => None,
        })
    }

    /// Drops the reserved words at the start of a command, keeping track of blocks.
    /// What's left is the command itself; nothing if the rest is a condition or a
    /// loop's header.
    fn strip_reserved(&mut self, mut words: Vec<(Vec<u8>, u32)>) -> Vec<(Vec<u8>, u32)> {
        if words.is_empty() {
            // `name()` on a line of its own: the `{` is on the next.
            return words;
        }
        // A function's name, waiting for its body's `{`: any other word means the body
        // isn't a `{ }` group (`name() ( … )`, rare), which is read as before.
        let mut pending = self.pending_function.take();
        loop {
            let Some((first, _)) = words.first() else {
                // `function name` with its `{` on the next line.
                self.pending_function = pending;
                return words;
            };
            match first.as_slice() {
                b"then" | b"do" | b"!" => {}
                b"else" => {
                    self.drop_check(|check| matches!(check, Statement::ListCheck { .. }));
                    self.emit(Statement::Branches(Branches::Else));
                }
                b"{" => match pending.take() {
                    Some(name) => {
                        self.blocks.push(Block::Function(name));
                        self.bodies.push(Body::default());
                    }
                    None => self.blocks.push(Block::Brace),
                },
                b"}" | b"fi" | b"done" => match self.blocks.pop() {
                    Some(Block::Function(name)) => {
                        if let Some(body) = self.bodies.pop() {
                            self.functions.insert(name, body.items);
                        }
                    }
                    Some(Block::If { .. }) => self.emit(Statement::Branches(Branches::End)),
                    _ => {}
                },
                b"esac" => {
                    if self.blocks.pop() == Some(Block::Case) {
                        self.emit(Statement::Branches(Branches::End));
                    }
                    self.cases.pop();
                }
                b"if" => {
                    // What the `if`'s lines depend on besides the `if` itself: the block
                    // around it, as `end_command` finds it.
                    let outer = self
                        .blocks
                        .iter()
                        .rev()
                        .take_while(|block| !matches!(block, Block::Function(_)))
                        .find_map(|block| block.condition());
                    self.emit(Statement::Branches(Branches::Start));
                    let check = folder_test(&words[1..], self.previous).and_then(|folder| {
                        self.emit_at(Statement::FolderCheck {
                            line: words[0].1,
                            folder,
                            outer,
                        })
                    });
                    if self.previous == Some(Op::And)
                        && let Some((name, entry)) = list_test(&words[1..], b"")
                    {
                        self.half_list_check = Some(HalfListCheck {
                            line: words[0].1,
                            name,
                            entry,
                            outer,
                        });
                    }
                    self.blocks.push(Block::If { check });
                    return Vec::new();
                }
                b"for" => {
                    // `for NAME in WORDS`: kept, so `. $NAME` inside can say which files.
                    let header = match words.as_slice() {
                        [_, (name, _), (keyword, _), list @ ..] if keyword == b"in" => {
                            let list = list.iter().map(|(raw, _)| raw.clone()).collect();
                            Some((name.clone(), list))
                        }
                        _ => None,
                    };
                    self.blocks.push(Block::Loop(header));
                    return Vec::new();
                }
                b"while" | b"until" | b"select" => {
                    self.blocks.push(Block::Loop(None));
                    return Vec::new();
                }
                b"case" => {
                    let subject = words.get(1).map(|(raw, _)| raw.as_slice());
                    self.cases.push(CaseSeen {
                        on_options: matches!(subject, Some(b"$-" | b"\"$-\"")),
                        ..CaseSeen::default()
                    });
                    self.blocks.push(Block::Case);
                    self.emit(Statement::Branches(Branches::Start));
                    return Vec::new();
                }
                b"elif" => {
                    // An `elif` means the chain isn't decided after all.
                    self.drop_check(|check| {
                        matches!(
                            check,
                            Statement::FolderCheck { .. } | Statement::ListCheck { .. }
                        )
                    });
                    self.emit(Statement::Branches(Branches::Next));
                    return Vec::new();
                }
                b"function" => {
                    // `function name`: drop the name too; the body's `{` follows.
                    words.remove(0);
                    pending = words.first().map(|(name, _)| name.clone());
                }
                _ => return words,
            }
            words.remove(0);
        }
    }

    /// [`Reader::emit`], saying where the statement went among the statements being
    /// written; `None` if it was dropped (after a function's `return`).
    fn emit_at(&mut self, statement: Statement) -> Option<usize> {
        let count = |reader: &Reader| match reader.bodies.last() {
            None => reader.statements.len(),
            Some(body) => body.items.len(),
        };
        let index = count(self);
        self.emit(statement);
        (count(self) > index).then_some(index)
    }

    /// Puts the list check in place when `words`, the command after `half`, is its second
    /// half and ends the condition: the same list and folder, now with `:*` (spec §7.2).
    fn finish_list_check(&mut self, half: HalfListCheck, words: &[(Vec<u8>, u32)]) {
        // `previous` is already the operator that ended `words`.
        if self.previous != Some(Op::Separator) {
            return;
        }
        let HalfListCheck {
            line,
            name,
            entry,
            outer,
        } = half;
        if list_test(words, b":*").is_none_or(|second| second != (name.clone(), entry.clone())) {
            return;
        }
        let index = self.emit_at(Statement::ListCheck {
            line,
            name,
            entry: parse_word(&entry, false),
            outer,
        });
        if let Some(Block::If { check }) = self.blocks.last_mut() {
            *check = index;
        }
    }

    /// Takes the innermost `if`'s check back out, if it is one of those `which` picks.
    fn drop_check(&mut self, which: fn(&Statement) -> bool) {
        // Copied out of the block (`usize` is `Copy`), so `self` is free to change below.
        if let Some(Block::If { check: Some(index) }) = self.blocks.last() {
            let index = *index;
            self.take_back(index, which);
        }
    }

    /// Takes back the check that [`Reader::emit_at`] put at `index`, if `is_check` picks it.
    fn take_back(&mut self, index: usize, is_check: fn(&Statement) -> bool) {
        match self.bodies.last_mut() {
            None => {
                if self.statements.get(index).is_some_and(is_check) {
                    self.statements.remove(index);
                }
            }
            Some(body) => {
                if let Some(Item::Statement(statement)) = body.items.get(index)
                    && is_check(statement)
                {
                    body.items.remove(index);
                }
            }
        }
    }

    /// Adds a statement to the file, or to the function body being read.
    fn emit(&mut self, statement: Statement) {
        match self.bodies.last_mut() {
            None => self.statements.push(statement),
            Some(body) if body.ended => {}
            Some(body) => {
                let statement = match body.after_return {
                    Some(condition) => with_doubt(statement, Some(condition)),
                    None => statement,
                };
                body.items.push(Item::Statement(statement));
            }
        }
    }

    /// The statements a call to `name` brings in: its body's, each keeping its own
    /// doubt and otherwise taking the call's (spec §7.2). `running` holds the functions
    /// being run, outermost first: one already there isn't run again, and none beyond
    /// [`MAX_CALL_DEPTH`].
    fn run(
        &self,
        name: &[u8],
        call_doubt: Option<Condition>,
        running: &mut Vec<Vec<u8>>,
    ) -> Vec<Statement> {
        let Some(body) = self.functions.get(name) else {
            return Vec::new();
        };
        if running.len() >= MAX_CALL_DEPTH || running.iter().any(|r| r == name) {
            return Vec::new();
        }
        running.push(name.to_vec());
        let mut statements = Vec::new();
        for item in body {
            match item {
                Item::Statement(statement) => {
                    statements.push(with_doubt(statement.clone(), call_doubt));
                }
                Item::Call {
                    name: called,
                    may_not_run,
                } => {
                    let doubt = may_not_run.or(call_doubt);
                    statements.extend(self.run(called, doubt, running));
                }
            }
        }
        running.pop();
        statements
    }

    /// Records `raw` as an assignment, if it is one.
    fn assignment(
        &mut self,
        raw: &[u8],
        line: u32,
        exported: bool,
        may_not_run: Option<Condition>,
    ) {
        let Some((name, append, value)) = assignment_split(raw) else {
            return;
        };
        let mut value = parse_value(value);
        if append {
            // `NAME+=value` is `NAME=$NAME` followed by the value.
            let mut source = b"$".to_vec();
            source.extend_from_slice(name);
            value.0.insert(
                0,
                Part::Param {
                    name: name.to_vec(),
                    op: word::ParamOp::Plain,
                    source,
                },
            );
        }
        self.emit(Statement::Assign {
            name: name.to_vec(),
            value,
            line,
            exported,
            may_not_run,
        });
    }
}

/// `statement` with `doubt` as its condition, unless it has one of its own: the
/// innermost block decides (spec §5).
fn with_doubt(mut statement: Statement, doubt: Option<Condition>) -> Statement {
    match &mut statement {
        Statement::Assign { may_not_run, .. }
        | Statement::Export { may_not_run, .. }
        | Statement::Unset { may_not_run, .. }
        | Statement::Source { may_not_run, .. }
        | Statement::Eval { may_not_run, .. }
        | Statement::ExportAll { may_not_run, .. }
        | Statement::Return { may_not_run, .. } => {
            if may_not_run.is_none() {
                *may_not_run = doubt;
            }
        }
        // The call's doubt is what the decided branch's lines depend on, unless the
        // `if` is inside a block of the body.
        Statement::FolderCheck { outer, .. } | Statement::ListCheck { outer, .. } => {
            if outer.is_none() {
                *outer = doubt;
            }
        }
        Statement::InteractiveCheck { .. } | Statement::Branches(_) => {}
    }
    statement
}

/// The folder of an `if`'s condition when it is one folder test and nothing else (spec
/// §7.2): `[ -d WORD ]`, `[[ -d WORD ]]` or `test -d WORD`, ended by `;` or a newline
/// (`ended_by`), so not `[ -d WORD ] && …`.
fn folder_test(condition: &[(Vec<u8>, u32)], ended_by: Option<Op>) -> Option<Word> {
    if ended_by != Some(Op::Separator) {
        return None;
    }
    let words: Vec<&[u8]> = condition.iter().map(|(raw, _)| raw.as_slice()).collect();
    let folder = match words.as_slice() {
        [b"[", b"-d", folder, b"]"] | [b"[[", b"-d", folder, b"]]"] | [b"test", b"-d", folder] => {
            *folder
        }
        _ => return None,
    };
    Some(parse_word(folder, false))
}

/// The list and the folder of one half of a list check (spec §7.2), as written: `NAME` and
/// `X` of `test -n "${NAME##*X}"` or `[ -n "${NAME##*X}" ]`. `ending`: what follows `X`
/// (nothing, or `:*`).
fn list_test(command: &[(Vec<u8>, u32)], ending: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let words: Vec<&[u8]> = command.iter().map(|(raw, _)| raw.as_slice()).collect();
    let tested = match words.as_slice() {
        [b"[", b"-n", tested, b"]"] | [b"test", b"-n", tested] => *tested,
        _ => return None,
    };
    let inside = tested.strip_prefix(b"\"${")?.strip_suffix(b"}\"")?;
    // The `}` taken off closes this `${`, not a later one (`"${A##*x}${B}"`).
    if word::closing_brace(&[inside, b"}"].concat()) != Some(inside.len()) {
        return None;
    }
    let (name, pattern) = inside.split_at(word::name_len(inside));
    let entry = pattern.strip_prefix(b"##*")?.strip_suffix(ending)?;
    // A quote, an escape, a `~` or a `*` of its own would make it another pattern.
    let plain = !entry.iter().any(|byte| {
        matches!(
            byte,
            b'"' | b'\'' | b'\\' | b'`' | b'~' | b'*' | b'?' | b'['
        )
    });
    (!name.is_empty() && !entry.is_empty() && plain).then(|| (name.to_vec(), entry.to_vec()))
}

/// Whether `set` with these arguments turns `allexport` on (`-a`, `-ea`, `-o allexport`) or
/// off (`+a`, `+o allexport`); `None` when it does neither.
fn export_all(args: &[(Vec<u8>, u32)]) -> Option<bool> {
    let mut found = None;
    let mut args = args.iter().map(|(raw, _)| raw.as_slice());
    while let Some([sign @ (b'-' | b'+'), letters @ ..]) = args.next() {
        // `--`, or a `-` alone: what follows are the shell's arguments.
        if letters.is_empty() || letters == b"-" {
            break;
        }
        let named = letters.contains(&b'o') && args.next() == Some(b"allexport");
        if named || letters.contains(&b'a') {
            found = Some(*sign == b'-');
        }
    }
    found
}

/// Whether `exec` has a program among its arguments. In `exec 2>file` the only one is the
/// number before the `>`.
fn runs_a_program(args: &[(Vec<u8>, u32)]) -> bool {
    args.iter()
        .any(|(raw, _)| !raw.iter().all(u8::is_ascii_digit))
}

/// The option letters at the start of a command's arguments (`-gx`, up to a `--`), and
/// the arguments after them.
fn split_options(args: &[(Vec<u8>, u32)]) -> (Vec<u8>, &[(Vec<u8>, u32)]) {
    let mut options = Vec::new();
    for (index, (raw, _)) in args.iter().enumerate() {
        match raw.as_slice() {
            b"--" => return (options, &args[index + 1..]),
            [b'-', letters @ ..] if !letters.is_empty() => options.extend_from_slice(letters),
            // `+x` takes an option away: a letter no caller reads.
            [b'+', ..] => options.push(b'+'),
            _ => return (options, &args[index..]),
        }
    }
    (options, &[])
}

/// An argument of `export` with the quotes around its name taken off, those around its
/// value kept: `"NAME=a b"c` is `NAME="a b"c`, `"NAME"=x` is `NAME=x`.
fn name_unquoted(raw: &[u8]) -> Vec<u8> {
    let end = match raw {
        [b'"', after @ ..] => closing_double(after),
        [b'\'', after @ ..] => closing(after, b'\''),
        _ => None,
    };
    let Some(end) = end else {
        return raw.to_vec();
    };
    let quote = &raw[..1];
    let (inside, after) = (&raw[1..=end], &raw[end + 2..]);
    match assignment_split(inside) {
        Some((_, _, value)) => {
            let name = &inside[..inside.len() - value.len()];
            [name, quote, value, quote, after].concat()
        }
        None if word::is_name(inside) => [inside, after].concat(),
        None => raw.to_vec(),
    }
}

/// `NAME=value` or `NAME+=value` split into (name, appends, value as written).
fn assignment_split(raw: &[u8]) -> Option<(&[u8], bool, &[u8])> {
    let len = word::name_len(raw);
    if len == 0 {
        return None;
    }
    match &raw[len..] {
        [b'=', value @ ..] => Some((&raw[..len], false, value)),
        [b'+', b'=', value @ ..] => Some((&raw[..len], true, value)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------
// Values.

/// Parses an assignment's value as written: quotes, escapes, `$` and `~`.
fn parse_value(raw: &[u8]) -> Word {
    if raw.starts_with(b"(") {
        // An array: never part of the environment as such.
        return Word(vec![Part::Unknowable(raw.to_vec())]);
    }
    parse_word(raw, true)
}

/// Builds the pieces of a word. `assignment`: `~` is also expanded after a `:`, as bash
/// does in assignments.
fn parse_word(raw: &[u8], assignment: bool) -> Word {
    let mut builder = Builder::default();
    let mut i = 0;
    while i < raw.len() {
        let rest = &raw[i..];
        i += match rest {
            [b'\\', b'\n', ..] => 2,
            [b'\\', c, ..] => {
                builder.literal(&[*c]);
                2
            }
            [b'\'', after @ ..] => {
                let end = closing(after, b'\'').unwrap_or(after.len());
                builder.literal(&after[..end]);
                end + 2
            }
            [b'"', after @ ..] => {
                let end = closing_double(after).unwrap_or(after.len());
                double_quoted(&after[..end], &mut builder);
                end + 2
            }
            [b'`', after @ ..] => {
                let end = closing(after, b'`').map_or(rest.len(), |e| e + 2);
                builder.part(Part::Unknowable(rest[..end].to_vec()));
                end
            }
            [b'$', ..] => dollar(rest, &mut builder),
            [b'~', ..] if i == 0 || (assignment && raw[i - 1] == b':') => tilde(rest, &mut builder),
            [c, ..] => {
                builder.literal(&[*c]);
                1
            }
            [] => 1,
        };
    }
    builder.finish()
}

/// Inside `"..."`: `\` escapes only `$`, `` ` ``, `"`, `\` and a newline.
fn double_quoted(inner: &[u8], builder: &mut Builder) {
    let mut i = 0;
    while i < inner.len() {
        let rest = &inner[i..];
        i += match rest {
            [b'\\', b'\n', ..] => 2,
            [b'\\', c @ (b'$' | b'`' | b'"' | b'\\'), ..] => {
                builder.literal(&[*c]);
                2
            }
            [b'`', after @ ..] => {
                let end = closing(after, b'`').map_or(rest.len(), |e| e + 2);
                builder.part(Part::Unknowable(rest[..end].to_vec()));
                end
            }
            [b'$', b'\'', ..] => {
                builder.literal(b"$");
                1
            }
            [b'$', ..] => dollar(rest, builder),
            [c, ..] => {
                builder.literal(&[*c]);
                1
            }
            [] => 1,
        };
    }
}

/// Handles the `$` expression at the start of `rest`; returns how many bytes it used.
fn dollar(rest: &[u8], builder: &mut Builder) -> usize {
    let len = dollar_len(rest).unwrap_or(rest.len()).min(rest.len());
    match rest {
        [b'$', b'{', after @ ..] if len >= 3 => {
            let content = &after[..len - 3];
            let inner = |w: &[u8]| parse_word(w, false);
            builder.part(word::parse_braced(content, &rest[..len], &inner));
            len
        }
        [b'$', b'(' | b'\'', ..] => {
            builder.part(Part::Unknowable(rest[..len].to_vec()));
            len
        }
        [b'$', after @ ..] if word::name_len(after) > 0 => {
            let name_len = word::name_len(after);
            builder.part(Part::Param {
                name: after[..name_len].to_vec(),
                op: word::ParamOp::Plain,
                source: rest[..=name_len].to_vec(),
            });
            name_len + 1
        }
        [
            b'$',
            b'0'..=b'9' | b'?' | b'$' | b'!' | b'#' | b'@' | b'*' | b'-',
            ..,
        ] => {
            builder.part(Part::Unknowable(rest[..2].to_vec()));
            2
        }
        _ => {
            builder.literal(b"$");
            1
        }
    }
}

/// `~` (the home folder) at the start of `rest`: `~` alone is `$HOME`; `~user` can't be
/// known statically.
fn tilde(rest: &[u8], builder: &mut Builder) -> usize {
    let end = rest
        .iter()
        .position(|&b| b == b'/' || b == b':')
        .unwrap_or(rest.len());
    if end == 1 {
        builder.part(Part::Param {
            name: b"HOME".to_vec(),
            op: word::ParamOp::Plain,
            source: b"~".to_vec(),
        });
    } else {
        builder.part(Part::Unknowable(rest[..end].to_vec()));
    }
    end
}

/// Collects parts, joining neighbouring literal bytes into one `Literal`.
#[derive(Default)]
struct Builder {
    parts: Vec<Part>,
    literal: Vec<u8>,
}

impl Builder {
    fn literal(&mut self, bytes: &[u8]) {
        self.literal.extend_from_slice(bytes);
    }

    fn part(&mut self, part: Part) {
        self.flush();
        self.parts.push(part);
    }

    fn flush(&mut self) {
        if !self.literal.is_empty() {
            self.parts
                .push(Part::Literal(std::mem::take(&mut self.literal)));
        }
    }

    fn finish(mut self) -> Word {
        self.flush();
        Word(self.parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A statement in short form: "line: NAME=value", "line: export NAME",
    /// "line: unset NAME", "line: . path" (`(loop)` for a loop's list), "line:
    /// interactive check", "line: eval words", "line: return", with `?` after the line when not certain and
    /// `(shell)` for an unexported assignment. Values are expanded with HOME=/h, OLD=old.
    /// Branch marks are left out: [`outline`] shows them.
    fn summary(text: &str) -> Vec<String> {
        outline(text)
            .into_iter()
            .filter(|line| !line.starts_with('['))
            .collect()
    }

    /// [`summary`] with the branch marks: "[start]", "[next]", "[else]", "[end]", and a
    /// folder check as "[folder WORD, outer]".
    fn outline(text: &str) -> Vec<String> {
        let known: HashMap<&[u8], &[u8]> = [(&b"HOME"[..], &b"/h"[..]), (b"OLD", b"old")]
            .into_iter()
            .collect();
        let lookup = |name: &[u8]| known.get(name).map(|v| v.to_vec());
        parse(text.as_bytes())
            .statements
            .iter()
            .map(|statement| match statement {
                Statement::Assign {
                    name,
                    value,
                    line,
                    exported,
                    may_not_run,
                } => format!(
                    "{line}{}: {}={}{}",
                    if may_not_run.is_none() { "" } else { "?" },
                    String::from_utf8_lossy(name),
                    String::from_utf8_lossy(&value.expand(&lookup).value),
                    if *exported { "" } else { " (shell)" },
                ),
                Statement::Export {
                    name,
                    line,
                    may_not_run,
                } => format!(
                    "{line}{}: export {}",
                    if may_not_run.is_none() { "" } else { "?" },
                    String::from_utf8_lossy(name)
                ),
                Statement::Unset {
                    name,
                    line,
                    may_not_run,
                } => format!(
                    "{line}{}: unset {}",
                    if may_not_run.is_none() { "" } else { "?" },
                    String::from_utf8_lossy(name)
                ),
                Statement::Source {
                    written,
                    from_loop,
                    line,
                    may_not_run,
                } => format!(
                    "{line}{}: . {}{}",
                    if may_not_run.is_none() { "" } else { "?" },
                    String::from_utf8_lossy(written),
                    if *from_loop { " (loop)" } else { "" }
                ),
                Statement::Eval {
                    written,
                    line,
                    may_not_run,
                } => format!(
                    "{line}{}: eval {}",
                    if may_not_run.is_none() { "" } else { "?" },
                    String::from_utf8_lossy(written),
                ),
                Statement::ExportAll { on, line, .. } => format!("{line}: allexport {on}"),
                Statement::InteractiveCheck { line } => format!("{line}: interactive check"),
                Statement::FolderCheck { folder, outer, .. } => format!(
                    "[folder {}, {outer:?}]",
                    String::from_utf8_lossy(&folder.expand(&lookup).value)
                ),
                Statement::ListCheck {
                    name, entry, outer, ..
                } => format!(
                    "[list {} {}, {outer:?}]",
                    String::from_utf8_lossy(name),
                    String::from_utf8_lossy(&entry.expand(&lookup).value)
                ),
                Statement::Return { line, may_not_run } => format!(
                    "{line}{}: return",
                    if may_not_run.is_none() { "" } else { "?" }
                ),
                Statement::Branches(mark) => match mark {
                    Branches::Start => "[start]".into(),
                    Branches::Next => "[next]".into(),
                    Branches::Else => "[else]".into(),
                    Branches::End => "[end]".into(),
                },
            })
            .collect()
    }

    #[test]
    fn plain_and_exported_assignments() {
        assert_eq!(
            summary("A=1\nexport B=2 C\nexport D=\"x y\" E='$HOME'\n"),
            [
                "1: A=1 (shell)",
                "2: B=2",
                "2: export C",
                "3: D=x y",
                "3: E=$HOME",
            ]
        );
    }

    #[test]
    fn references_tilde_and_append() {
        assert_eq!(
            summary(
                "export PATH=\"$HOME/bin:$PATH\"\nX=~/a:~/b\nY=a~b\nexport OLD+=:new\nZ=~other/x\n"
            ),
            [
                "1: PATH=/h/bin:$PATH",
                "2: X=/h/a:/h/b (shell)",
                "3: Y=a~b (shell)",
                "4: OLD=old:new",
                "5: Z=~other/x (shell)",
            ]
        );
    }

    #[test]
    fn quoting_and_escapes() {
        assert_eq!(
            summary(r#"A="a \"b\" \$c \x" B=a\ b C='it'"'"'s' D=$'\t'"#),
            [
                r#"1: A=a "b" $c \x (shell)"#,
                "1: B=a b (shell)",
                "1: C=it's (shell)",
                r"1: D=$'\t' (shell)",
            ]
        );
    }

    #[test]
    fn command_substitution_is_kept_as_written() {
        assert_eq!(
            summary("export UID_NOW=$(id -u)\nexport T=`date`\nexport N=$1\n"),
            ["1: UID_NOW=$(id -u)", "2: T=`date`", "3: N=$1"]
        );
    }

    #[test]
    fn blocks_make_lines_uncertain() {
        let text = "\
if [ -d \"$HOME/bin\" ]; then
    PATH=\"$HOME/bin:$PATH\"
fi
export AFTER=1
for d in a b; do export LOOP=$d; done
case $TERM in
    xterm*) export CASE=x ;;
    *) ;;
esac
f() {
    export IN_FUNCTION=1
}
function g {
    export IN_G=1
}
export END=1
";
        assert_eq!(
            summary(text),
            [
                "2?: PATH=/h/bin:$PATH (shell)",
                "4: AFTER=1",
                "5?: LOOP=$d",
                "7?: CASE=x",
                // Function bodies run where they're called: f and g never are.
                "16: END=1",
            ]
        );
    }

    /// Spec §7.2, Functions.
    #[test]
    fn an_eval_is_kept_as_written_and_runs_with_its_function() {
        assert_eq!(
            summary("eval \"$(tool env)\"\n[ -x /x ] && eval `a b` c\n(eval x)\n"),
            ["1: eval \"$(tool env)\"", "2?: eval `a b` c"]
        );
        assert_eq!(summary("f() {\n  eval \"$1\"\n}\n"), Vec::<String>::new());
        assert_eq!(summary("f() {\n  eval x\n}\nf\n"), ["2: eval x"]);
    }

    #[test]
    fn a_function_runs_where_it_is_called() {
        let text = "\
gawkpath_append () {
\t[ -z \"$AWKPATH\" ] && AWKPATH=x
\texport AWKPATH=\"$AWKPATH:$*\"
}
add() {
    export ADDED=1
    . ~/.from_function
}
export BEFORE=1
add
if [ -n \"$X\" ]; then
    add
fi
echo x | add
( add )
";
        assert_eq!(
            summary(text),
            [
                "9: BEFORE=1",
                "6: ADDED=1",
                "7: . ~/.from_function",
                "6?: ADDED=1",
                "7?: . ~/.from_function",
            ]
        );
    }

    #[test]
    fn calls_inside_a_body_are_looked_up_when_it_runs() {
        let text = "\
outer() { inner; export OUTER=1; }
inner() { export INNER=$1; }
outer
";
        assert_eq!(summary(text), ["2: INNER=$1", "1: OUTER=1"]);
    }

    #[test]
    fn recursion_and_depth_stop() {
        let text = "\
loop() { export L=1; loop; }
a() { export A=1; b; }
b() { export B=1; c; }
c() { export C=1; d; }
d() { export D=1; }
loop
a
";
        // d would be the fourth call deep.
        assert_eq!(summary(text), ["1: L=1", "2: A=1", "3: B=1", "4: C=1"]);
    }

    #[test]
    fn a_return_ends_the_function_not_the_file() {
        let text = "\
f() {
    export ONE=1
    if [ -z \"$X\" ]; then return; fi
    export TWO=2
    return
    export NEVER=1
}
f
export AFTER=1
";
        assert_eq!(summary(text), ["2: ONE=1", "4?: TWO=2", "9: AFTER=1"]);
    }

    #[test]
    fn the_latest_definition_is_the_one_called_and_groups_still_doubt() {
        let text = "\
function f {
    export V=old
}
function f
{
    export V=new
}
f
{ export GROUP=1; }
";
        assert_eq!(summary(text), ["6: V=new", "9?: GROUP=1"]);
    }

    #[test]
    fn one_line_if_and_and_or() {
        assert_eq!(
            summary(
                "if true; then export A=1; else export A=2; fi\n[ -x f ] && export B=1 || export C=1\nexport D=1\n"
            ),
            ["1?: A=1", "1?: A=2", "2?: B=1", "2?: C=1", "3: D=1"]
        );
    }

    #[test]
    fn branches_are_marked_where_they_start_and_end() {
        let text = "if a; then\n  X=1\nelif b; then\n  X=2\nelse\n  if c; then Y=1; fi\nfi\n\
                    case $1 in\n  a) Z=1 ;;\n  *) Z=2 ;;\nesac\nwhile x; do W=1; done\n{ V=1; }\n";
        assert_eq!(
            outline(text),
            [
                "[start]",
                "2?: X=1 (shell)",
                "[next]",
                "4?: X=2 (shell)",
                "[else]",
                "[start]",
                "6?: Y=1 (shell)",
                "[end]",
                "[end]",
                "[start]",
                "[next]",
                "9?: Z=1 (shell)",
                "[next]",
                "10?: Z=2 (shell)",
                "[end]",
                "12?: W=1 (shell)",
                "13?: V=1 (shell)",
            ]
        );
    }

    #[test]
    fn folder_checks_are_recognised_in_their_three_forms_only() {
        let folders = |text: &str| -> Vec<String> {
            outline(text)
                .into_iter()
                .filter(|line| line.starts_with("[folder"))
                .collect()
        };
        assert_eq!(
            folders(
                "if [ -d \"$HOME/bin\" ] ; then X=1; fi\nif [[ -d ~/a ]]\nthen X=1; fi\n\
                 if test -d /opt; then X=1; fi\n"
            ),
            [
                "[folder /h/bin, None]",
                "[folder /h/a, None]",
                "[folder /opt, None]"
            ]
        );
        // Another test, a test with more after it, a negation, an `elif`.
        let none = "if [ -e /a ]; then X=1; fi\nif [ -d /a ] && b; then X=1; fi\n\
                    if ! [ -d /a ]; then X=1; fi\nif [ -d /a ]; then X=1; elif b; then X=2; fi\n";
        assert_eq!(folders(none), Vec::<String>::new());
        // Inside a loop, and in a function called inside an `if`: the decided branch
        // still depends on that.
        assert_eq!(
            folders("while x; do\n  if [ -d /a ]; then X=1; fi\ndone\n"),
            ["[folder /a, Some(Loop)]"]
        );
        assert_eq!(
            folders("f() {\n  if [ -d /a ]; then X=1; fi\n}\nif y; then f; fi\n"),
            ["[folder /a, Some(If)]"]
        );
    }

    #[test]
    fn list_checks_are_recognised_in_their_one_form_only() {
        let lists = |condition: &str, rest: &str| -> Vec<String> {
            outline(&format!("if {condition}; then\n  X=1\n{rest}fi\n"))
                .into_iter()
                .filter(|line| line.starts_with("[list"))
                .collect()
        };
        let snapd = r#"test -n "${PATH##*/s}" && test -n "${PATH##*/s:*}""#;
        assert_eq!(lists(snapd, ""), ["[list PATH /s, None]"]);
        let brackets = r#"[ -n "${PATH##*${HOME}/s}" ] && [ -n "${PATH##*${HOME}/s:*}" ]"#;
        assert_eq!(lists(brackets, ""), ["[list PATH /h/s, None]"]);

        // Another branch, `||`, a negation, one half, two lists, two folders, the halves
        // swapped, more after them, a pattern of its own, two references in one word.
        assert_eq!(lists(snapd, "elif b; then X=2\n"), Vec::<String>::new());
        assert_eq!(lists(snapd, "else X=2\n"), Vec::<String>::new());
        for other in [
            r#"test -n "${PATH##*/s}" || test -n "${PATH##*/s:*}""#,
            r#"! test -n "${PATH##*/s}" && test -n "${PATH##*/s:*}""#,
            r#"test -n "${PATH##*/s}""#,
            r#"test -n "${PATH##*/s}" && test -n "${LIST##*/s:*}""#,
            r#"test -n "${PATH##*/s}" && test -n "${PATH##*/t:*}""#,
            r#"test -n "${PATH##*/s:*}" && test -n "${PATH##*/s}""#,
            r#"test -n "${PATH##*/s}" && test -n "${PATH##*/s:*}" && x"#,
            r#"test -n "${PATH##*/s}" && x && test -n "${PATH##*/s:*}""#,
            r#"test -n "${PATH##*/?}" && test -n "${PATH##*/?:*}""#,
            r#"test -n "${PATH##*/s}${B}" && test -n "${PATH##*/s}${B:*}""#,
            r#"test -n "${PATH#*/s}" && test -n "${PATH#*/s:*}""#,
        ] {
            assert_eq!(lists(other, ""), Vec::<String>::new(), "{other}");
        }
        // In a function called inside an `if`: the lines still depend on that.
        let called = format!("f() {{\n  if {snapd}; then X=1; fi\n}}\nif y; then f; fi\n");
        assert!(outline(&called).contains(&"[list PATH /s, Some(If)]".to_string()));
    }

    #[test]
    fn a_function_body_keeps_its_branch_marks_for_the_call() {
        let text = "f() {\n  if a; then X=1; else X=2; fi\n}\nf\n";
        assert_eq!(
            outline(text),
            [
                "[start]",
                "2?: X=1 (shell)",
                "[else]",
                "2?: X=2 (shell)",
                "[end]"
            ]
        );
    }

    #[test]
    fn things_that_dont_last_are_skipped() {
        assert_eq!(
            summary(
                "LANG=C sort f\n(export SUB=1)\necho x | export P=1\nexport BG=1 &\nexport KEPT=1\n"
            ),
            ["5: KEPT=1"]
        );
    }

    #[test]
    fn unset_and_comments() {
        assert_eq!(
            summary(
                "# export NO=1\nexport A=1 # trailing\nunset A B\nunset -f func\nB=x#notcomment\n"
            ),
            [
                "2: A=1",
                "3: unset A",
                "3: unset B",
                "5: B=x#notcomment (shell)"
            ]
        );
    }

    #[test]
    fn sourcing_is_a_statement_with_its_line() {
        let text = "export A=1\nif [ -f ~/.bashrc ]; then\n    . \"$HOME/.bashrc\"\nfi\nsource /etc/x\n\
                    (. /in/a/subshell)\n";
        assert_eq!(
            summary(text),
            ["1: A=1", "3?: . \"$HOME/.bashrc\"", "5: . /etc/x"]
        );
        // The collector says what became of it: the parser adds no note.
        assert_eq!(parse(text.as_bytes()).notes, []);
    }

    #[test]
    fn a_backslash_before_the_command_name_changes_nothing() {
        // nvm's installer writes `\.`, so no alias named `.` can take its place.
        assert_eq!(
            summary("[ -s \"$NVM_DIR/nvm.sh\" ] && \\. \"$NVM_DIR/nvm.sh\"\n\\export A=1\n"),
            ["1?: . \"$NVM_DIR/nvm.sh\"", "2: A=1"]
        );
    }

    #[test]
    fn sourcing_a_loop_variable_names_the_loop_list() {
        // Debian's /etc/profile: which files, not `$i`.
        assert_eq!(
            summary(
                "for i in /etc/profile.d/*.sh; do\n  if [ -r $i ]; then\n    . $i\n  fi\ndone\n\
                 for f in a b; do . \"${f}\"; done\nwhile read j; do . $j; done\n. $i\n"
            ),
            [
                "3?: . /etc/profile.d/*.sh (loop)",
                "6?: . a b (loop)",
                // Not a `for` loop's variable, or outside the loop: as written.
                "7?: . $j",
                "8: . $i",
            ]
        );
    }

    #[test]
    fn the_usual_interactive_checks_are_recognised() {
        // Debian's and Ubuntu's ~/.bashrc, bash's own example, Arch's.
        for text in [
            "case $- in\n    *i*) ;;\n      *) return;;\nesac\n",
            "case \"$-\" in *i*) ;; *) return ;; esac\n",
            "[ -z \"$PS1\" ] && return\n",
            "[ -z $PS1 ] && return\n",
            "test -z \"$PS1\" && return\n",
            "[[ $- != *i* ]] && return\n",
        ] {
            let line = if text.starts_with("case $- in\n") {
                3
            } else {
                1
            };
            assert_eq!(
                summary(text),
                [format!("{line}: interactive check")],
                "{text}"
            );
        }
    }

    #[test]
    fn other_returns_are_plain_returns() {
        assert_eq!(
            summary(
                "[ -n \"$DONE\" ] && return\nif [ -z \"$PS1\" ]; then return; fi\n\
                 case $- in *x*) return;; esac\nf() { return 1; }\nreturn\n"
            ),
            // Not one of the recognised forms: line 1 tests something else, line 2 is an
            // `if`, line 3 a different pattern. Line 4 is a function's own return.
            ["1?: return", "2?: return", "3?: return", "5: return"]
        );
    }

    #[test]
    fn a_source_path_is_known_when_written_out_or_from_home() {
        let path = |written: &str| {
            source_path(written.as_bytes(), b"/home/u").map(|p| String::from_utf8(p).unwrap())
        };
        assert_eq!(path("/etc/x").as_deref(), Some("/etc/x"));
        assert_eq!(path("~/.bashrc").as_deref(), Some("/home/u/.bashrc"));
        assert_eq!(
            path("\"$HOME/.cargo/env\"").as_deref(),
            Some("/home/u/.cargo/env")
        );
        assert_eq!(path("${HOME}/.x").as_deref(), Some("/home/u/.x"));
        // Anything else is known only when the shell runs.
        for written in [
            "\"$NVM_DIR/nvm.sh\"",
            "$(dirname $0)/x",
            "relative/file",
            ".bash_aliases",
            "~other/.bashrc",
            "/etc/profile.d/*.sh",
            "",
        ] {
            assert_eq!(path(written), None, "{written}");
        }
    }

    #[test]
    fn multi_line_values_and_continuations_keep_line_numbers() {
        assert_eq!(
            summary("export A=\"one\ntwo\"\nexport B=1 \\\n  C=2\nexport D=3\n"),
            ["1: A=one\ntwo", "3: B=1", "4: C=2", "5: D=3"]
        );
    }

    #[test]
    fn a_command_after_a_trailing_operator_still_depends_on_it() {
        assert_eq!(
            summary("[ -d /x ] &&\n\n  export A=1\nfalse || # why\nexport B=2\nexport C=3\n"),
            ["3?: A=1", "5?: B=2", "6: C=3"]
        );
        // The last command of a pipeline runs in a copy of the shell.
        assert_eq!(summary("echo x |\nexport D=4\nexport E=5\n"), ["3: E=5"]);
    }

    #[test]
    fn a_case_arm_with_alternatives_on_one_line() {
        assert_eq!(
            summary("case \"$TERM\" in xterm|rxvt) export A=1;; (a|b) export B=2;; esac\n"),
            ["1?: A=1", "1?: B=2"]
        );
    }

    #[test]
    fn quoted_exports_and_declare() {
        assert_eq!(
            summary(
                "export \"A=1 $OLD\"\nexport 'B=$x'\nexport \"C\"=3\nexport \"D\"\nexport \"OLD+=:x\"y\n"
            ),
            [
                "1: A=1 old",
                "2: B=$x",
                "3: C=3",
                "4: export D",
                "5: OLD=old:xy",
            ]
        );
        assert_eq!(
            summary(
                "declare -x A=1\ntypeset -rx B\ndeclare C=3\nexport -- D=4\n\
                 f() { declare -x E=5; declare -gx F=6; }\nf\ndeclare -a G=(1)\n"
            ),
            [
                "1: A=1",
                "2: export B",
                "3: C=3 (shell)",
                "4: D=4",
                "5: F=6",
            ]
        );
    }

    #[test]
    fn an_export_that_cant_be_read_says_so() {
        for text in ["export $(cat .env)\n", "export \"$X\"\n", "export -n A\n"] {
            let parsed = parse(text.as_bytes());
            assert!(parsed.statements.is_empty(), "{text}");
            assert_eq!(
                parsed.notes,
                [ignored(
                    1,
                    LineProblem::ExportNotRead,
                    Consequence::MayBeMissing
                )],
                "{text}"
            );
        }
        // Nothing to say about a function, or a list of what is exported.
        assert_eq!(parse(b"export -f f\nexport -p\nexport\n").notes, []);
    }

    #[test]
    fn arithmetic_is_one_word() {
        let text = "export A=1\n(( n = 1 << 2 ))\nexport B=2\nfor ((i=0; i<3; i++)); do export C=$i; done\n\
                    ((n > 1)) && export D=4\n((echo a); export E=5)\nexport F=6\n";
        assert_eq!(
            summary(text),
            ["1: A=1", "3: B=2", "4?: C=$i", "5?: D=4", "7: F=6"]
        );
        assert_eq!(parse(text.as_bytes()).notes, []);
    }

    #[test]
    fn a_heredoc_that_never_ends_says_so() {
        let parsed = parse(b"export A=1\ncat <<EOF\nexport B=2\n");
        assert_eq!(parsed.statements.len(), 1);
        assert_eq!(
            parsed.notes,
            [ignored(
                2,
                LineProblem::UnclosedHereDocument,
                Consequence::RestOfFileLeftOut
            )]
        );
        assert_eq!(parse(b"cat <<EOF\nx\nEOF").notes, []);
    }

    #[test]
    fn an_escaped_quote_in_dollar_quotes_doesnt_end_them() {
        assert_eq!(
            summary("export A=$'it\\'s'\nexport B=\"costs $'5'\"\nexport C=\"5$'\"\nexport D=4\n"),
            ["1: A=$'it\\'s'", "2: B=costs $'5'", "3: C=5$'", "4: D=4"]
        );
    }

    #[test]
    fn heredoc_bodies_are_not_commands() {
        assert_eq!(
            summary(
                "cat <<EOF\nexport NO=1\nEOF\nexport YES=1\ncat <<-'END' >f\n\texport NO2=1\n\tEND\nexport YES2=1\n"
            ),
            ["4: YES=1", "8: YES2=1"]
        );
    }

    #[test]
    fn an_unclosed_quote_stops_with_a_note() {
        let parsed = parse(b"export A=1\nexport B=\"never\nexport C=1\n");
        assert_eq!(parsed.statements.len(), 1);
        assert_eq!(
            parsed.notes,
            [ignored(
                2,
                LineProblem::UnclosedQuoteOrBracket,
                Consequence::RestOfFileLeftOut
            )]
        );
    }

    /// bash closes `${…}` at the first `}` that isn't quoted, escaped or inside a nested
    /// `${…}` or `$(…)`: a bare `{` doesn't nest. Each expected value checked against
    /// bash 5.2 (2026-12-13). bash-completion line 849 stopped the parser before this.
    #[test]
    fn a_bare_brace_inside_a_parameter_doesnt_nest() {
        assert_eq!(
            summary(concat!(
                "X=${X%%[<{().[]*}\n",
                "export A=${OLD:+a{b}c}\n",
                "export B=\"${OLD:+\"}\"}y\"\n",
                "export C=${OLD:+'}'}v\n",
                "export D=${OLD:+${OLD}}x\n",
                "export E=${OLD:+\\}}w\n",
                "export F=1\n",
            )),
            [
                "1: X=${X%%[<{().[]*} (shell)",
                "2: A=a{bc}",
                "3: B=}y",
                "4: C=}v",
                "5: D=oldx",
                "6: E=}w",
                "7: F=1",
            ]
        );
        assert_eq!(parse(b"X=${X%%[<{().[]*}\n").notes, []);
    }

    #[test]
    fn arrays_and_odd_values_dont_break_parsing() {
        assert_eq!(
            summary(
                "ARR=(a b \"c d\")\nexport A=${OLD:-x}${MISSING:-y} B=${#OLD} C=$\nexport D=1\n"
            ),
            [
                "1: ARR=(a b \"c d\") (shell)",
                "2: A=old${MISSING:-y}",
                "2: B=${#OLD}",
                "2: C=$",
                "3: D=1",
            ]
        );
    }

    /// Startup files are untrusted input: no text may make the parser panic. Random
    /// mixes of the characters that matter to the shell, from a fixed seed so a failure
    /// can be repeated.
    #[test]
    fn never_panics_on_random_text() {
        const ALPHABET: &[u8] = b"AB=$({})`'\"\\\n\t ;&|<>#~:-+!0EOF\xff";
        // A tiny linear congruential generator: good enough to vary the input, and no
        // crate needed.
        let mut seed: u64 = 0x5eed;
        let mut next = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize
        };
        for _ in 0..5000 {
            let len = next() % 40;
            let text: Vec<u8> = (0..len)
                .map(|_| ALPHABET[next() % ALPHABET.len()])
                .collect();
            let parsed = parse(&text);
            for statement in &parsed.statements {
                if let Statement::Assign { value, .. } = statement {
                    value.expand(&|_| Some(b"x".to_vec()));
                }
            }
        }
    }

    #[test]
    fn a_typical_debian_profile() {
        let text = r#"# ~/.profile: executed by the command interpreter for login shells.
if [ -n "$BASH_VERSION" ]; then
    # include .bashrc if it exists
    if [ -f "$HOME/.bashrc" ]; then
	. "$HOME/.bashrc"
    fi
fi

# set PATH so it includes user's private bin if it exists
if [ -d "$HOME/bin" ] ; then
    PATH="$HOME/bin:$PATH"
fi
export EDITOR=vim
"#;
        assert_eq!(parse(text.as_bytes()).notes, []);
        assert_eq!(
            summary(text),
            [
                "5?: . \"$HOME/.bashrc\"",
                "11?: PATH=/h/bin:$PATH (shell)",
                "13: EDITOR=vim"
            ]
        );
    }
}
