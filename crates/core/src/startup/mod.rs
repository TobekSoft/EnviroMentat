//! Startup files: reading what they set without running them (spec §7.1, §7.2).
//!
//! Each format has its own parser; all of them produce [`Statement`]s holding
//! [`word::Word`]s, so one step can then put the files in order and expand them.

pub mod environment_d;
pub mod order;
pub mod pam_env;
pub mod shell;
pub mod stack;
pub mod word;

use std::collections::BTreeSet;

use word::Word;

use crate::model::{Condition, Consequence, FileNote, LineNote, LineProblem};

/// The note for a line with `problem`, which has `consequence`.
fn ignored(line: u32, problem: LineProblem, consequence: Consequence) -> FileNote {
    FileNote::Line {
        line,
        note: LineNote::Ignored {
            problem,
            consequence,
        },
    }
}

/// One thing a startup file does to the environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Statement {
    /// `NAME=value`.
    Assign {
        name: Vec<u8>,
        value: Word,
        /// Line number, counted from 1.
        line: u32,
        /// Reaches the environment. Always, outside shell files; in a shell file only
        /// with `export` (or when the name is exported already).
        exported: bool,
        /// `Some(what it depends on)` when whether the line runs isn't known (inside
        /// `if`, a loop, a function, after `&&` ...).
        may_not_run: Option<Condition>,
    },
    /// `export NAME`, without a value: an existing shell variable reaches the
    /// environment from here on.
    Export {
        name: Vec<u8>,
        line: u32,
        may_not_run: Option<Condition>,
    },
    /// `unset NAME`.
    Unset {
        name: Vec<u8>,
        line: u32,
        may_not_run: Option<Condition>,
    },
    /// `. file` or `source file`: reads another file here (spec §7.2). `written` is the
    /// path as written (`"$HOME/.bashrc"`), or, for a `for` loop's variable, the loop's
    /// list (`/etc/profile.d/*.sh`). Whether it is followed is the collector's to say.
    Source {
        written: Vec<u8>,
        /// `written` is a `for` loop's list, not one path.
        from_loop: bool,
        line: u32,
        may_not_run: Option<Condition>,
    },
    /// `eval WORDS`: runs what a command printed, so it can set names no line shows. The
    /// views don't use it; `how-to` recognises some and says when it can't (spec §10).
    Eval {
        /// What follows `eval`, as written (`"$(dircolors -b)"`).
        written: Vec<u8>,
        line: u32,
        may_not_run: Option<Condition>,
    },
    /// `set -a` or `set +a` (`-o allexport`): from here on, plain assignments are exported
    /// too, or no longer (spec §7.2).
    ExportAll {
        on: bool,
        line: u32,
        may_not_run: Option<Condition>,
    },
    /// A recognised interactive check (`case $- in *i*) ;; *) return;; esac`,
    /// `[ -z "$PS1" ] && return`): the rest of the file runs only in an interactive
    /// shell. Decided by the context, not left as a doubt (spec §7.2).
    InteractiveCheck { line: u32 },
    /// A recognised folder check: an `if` whose whole condition is one folder test
    /// (`[ -d WORD ]`, `[[ -d WORD ]]`, `test -d WORD`), with no `elif`. Comes right after
    /// the chain's [`Branches::Start`]. Decided by looking, not left as a doubt (spec §7.2).
    FolderCheck {
        line: u32,
        /// The folder, as written.
        folder: Word,
        /// What the lines of the branch that runs depend on once this `if` is decided:
        /// the block around the `if`, if any.
        outer: Option<Condition>,
    },
    /// A recognised "is it in the list already?" check: an `if` whose whole condition is
    /// `test -n "${NAME##*X}" && test -n "${NAME##*X:*}"` (or with `[ ... ]`), with no
    /// `elif` or `else`. Placed as [`Statement::FolderCheck`] is. Decided when the list is
    /// known, not left as a doubt (spec §7.2).
    ListCheck {
        /// The `if` line.
        line: u32,
        /// The list, `NAME`.
        name: Vec<u8>,
        /// The folder looked for, `X`, as written.
        entry: Word,
        /// As in [`Statement::FolderCheck`].
        outer: Option<Condition>,
    },
    /// Any other `return` outside a function: the file stops here, if this line runs.
    Return {
        line: u32,
        may_not_run: Option<Condition>,
    },
    /// A chain of alternative branches (`if`/`elif`/`else`/`fi`, a `case`'s arms) starts,
    /// moves to its next branch, or ends: at most one branch runs, so each is read from
    /// the state before the chain (spec §7.2).
    Branches(Branches),
}

/// Where a [`Statement::Branches`] is in its chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Branches {
    /// `if`, `case`: the first branch starts.
    Start,
    /// `elif`, a `case` pattern's `)`: the branch before ends, the next starts.
    Next,
    /// `else`: as `Next`, and the branch is the one that runs when no other does.
    Else,
    /// `fi`, `esac`.
    End,
}

/// What a parser found in one file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    pub statements: Vec<Statement>,
    /// What is worth saying about the file, e.g. that line 4's `export` isn't allowed
    /// there. Facts, worded by the front ends; never a value: it could be a secret.
    pub notes: Vec<FileNote>,
    /// Lines that hold more than one setting or command, or a part of one that runs over
    /// several lines: not to be changed or deleted by themselves. Shell files only.
    pub shared_lines: BTreeSet<u32>,
    /// The first line that can end the file (`return`, `exec`), or the start of the block
    /// it's in: a line added below may never run. Shell files only.
    pub stops_at: Option<u32>,
    /// The same for an interactive check: below it, only interactive shells go on.
    pub interactive_from: Option<u32>,
}

/// The file's lines, with a line ending in `\` joined to the next (both formats allow
/// it). Each comes with the number of its first line, counted from 1.
fn logical_lines(text: &[u8]) -> Vec<(u32, Vec<u8>)> {
    let mut lines = Vec::new();
    let mut current: Option<(u32, Vec<u8>)> = None;
    for (index, raw) in text.split(|&byte| byte == b'\n').enumerate() {
        let number = u32::try_from(index + 1).unwrap_or(u32::MAX);
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        // `get_or_insert_with` starts a new line only when none is being continued.
        let (_, line) = current.get_or_insert_with(|| (number, Vec::new()));
        match raw.strip_suffix(b"\\") {
            Some(start) => line.extend_from_slice(start),
            None => {
                line.extend_from_slice(raw);
                // `take` moves the finished line out, leaving `None` behind.
                lines.extend(current.take());
            }
        }
    }
    lines.extend(current);
    lines
}

/// `bytes` without leading spaces and tabs.
fn trim_start(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|byte| !matches!(byte, b' ' | b'\t'))
        .unwrap_or(bytes.len());
    &bytes[start..]
}

/// `bytes` without trailing spaces and tabs.
fn trim_end(bytes: &[u8]) -> &[u8] {
    let end = bytes
        .iter()
        .rposition(|byte| !matches!(byte, b' ' | b'\t'))
        .map_or(0, |last| last + 1);
    &bytes[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logical_lines_join_continuations_and_keep_first_numbers() {
        let lines = logical_lines(b"A=1\nB=2\\\n3\r\n\nC=4");
        assert_eq!(
            lines,
            [
                (1, b"A=1".to_vec()),
                (2, b"B=23".to_vec()),
                (4, b"".to_vec()),
                (5, b"C=4".to_vec()),
            ]
        );
    }

    #[test]
    fn a_continuation_at_the_end_still_counts() {
        assert_eq!(logical_lines(b"A=1\\"), [(1, b"A=1".to_vec())]);
    }

    #[test]
    fn trimming() {
        assert_eq!(trim_start(b" \tA = 1 "), b"A = 1 ");
        assert_eq!(trim_end(b" A\t "), b" A");
        assert_eq!(trim_end(b"  "), b"");
    }
}
