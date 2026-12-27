//! `eval` lines in startup files (spec §10, `how-to`): the two in the stock `~/.bashrc`
//! are recognised by the command whose output they run; any other may set anything.

use crate::RawText;
use crate::model::Location;
use crate::startup::Statement;
use crate::startup::stack::StartupFile;
use crate::startup::word::{Part, Word};

/// Stands for "a line whose effect isn't known" where a variable's name is asked for. Not a
/// possible name, so no file can set it.
pub(super) const UNKNOWN: &str = "(eval)";

/// The commands recognised, each with the names its output sets (dircolors(1),
/// lesspipe(1)).
const COMMANDS: [(&str, &[&str]); 2] = [
    ("dircolors", &["LS_COLORS"]),
    ("lesspipe", &["LESSOPEN", "LESSCLOSE"]),
];

/// `files` with each `eval` that sets `name` written as an assignment to it, so that the
/// stacks' assembly decides, as for any line, whether it is read. For [`UNKNOWN`], each
/// `eval` that isn't recognised.
pub(super) fn as_assignments(files: &[StartupFile], name: &RawText) -> Vec<StartupFile> {
    files
        .iter()
        .map(|file| {
            let mut file = file.clone();
            for statement in &mut file.parsed.statements {
                let Statement::Eval {
                    written,
                    line,
                    may_not_run,
                } = statement
                else {
                    continue;
                };
                let sets = match recognised(written) {
                    Some((_, names)) => names.iter().any(|set| set.as_bytes() == name.as_bytes()),
                    None => name.as_bytes() == UNKNOWN.as_bytes(),
                };
                if sets {
                    *statement = Statement::Assign {
                        name: name.as_bytes().to_vec(),
                        // `take` moves the text out; the `eval` it came from is replaced.
                        value: Word(vec![Part::Unknowable(std::mem::take(written))]),
                        line: *line,
                        exported: true,
                        may_not_run: *may_not_run,
                    };
                }
            }
            for source in &mut file.sources {
                if let Some(read) = &mut source.file {
                    // One file in, one file out.
                    if let Some(done) = as_assignments(std::slice::from_ref(read), name).pop() {
                        *read = done;
                    }
                }
            }
            file
        })
        .collect()
}

/// The recognised command an `eval` runs, and the names it sets: `"$(dircolors -b)"`,
/// `"$(SHELL=/bin/sh lesspipe)"`. `None` for anything else, a command with a pipe or a
/// variable in it included.
fn recognised(written: &[u8]) -> Option<(&'static str, &'static [&'static str])> {
    let written = std::str::from_utf8(written).ok()?;
    let unquoted = written
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(written);
    let command = unquoted
        .strip_prefix("$(")
        .and_then(|rest| rest.strip_suffix(')'))
        .or_else(|| unquoted.strip_prefix('`')?.strip_suffix('`'))?;
    let plain = |c: char| c.is_ascii_alphanumeric() || " -_./~=".contains(c);
    if !command.chars().all(plain) {
        return None;
    }
    // `SHELL=/bin/sh lesspipe`: a setting for that command alone comes first.
    let program = command
        .split_whitespace()
        .find(|word| !word.contains('='))?;
    let program = program.rsplit('/').next()?;
    COMMANDS.into_iter().find(|(known, _)| *known == program)
}

/// The recognised command behind the line at `at` in `files`, or in a file they read, if it
/// is an `eval` that sets `name`.
pub(super) fn command(
    files: &[StartupFile],
    at: &Location,
    name: &RawText,
) -> Option<&'static str> {
    files.iter().find_map(|file| {
        let here = file
            .parsed
            .statements
            .iter()
            .filter(|_| file.path == at.file)
            .find_map(|statement| match statement {
                Statement::Eval { written, line, .. } if Some(*line) == at.line => {
                    recognised(written)
                        .filter(|(_, names)| {
                            names.iter().any(|set| set.as_bytes() == name.as_bytes())
                        })
                        .map(|(command, _)| command)
                }
                _ => None,
            });
        here.or_else(|| {
            file.sources
                .iter()
                .filter_map(|source| source.file.as_ref())
                .find_map(|read| command(std::slice::from_ref(read), at, name))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stock_evals_are_recognised() {
        let command = |written: &str| recognised(written.as_bytes()).map(|(command, _)| command);
        assert_eq!(command(r#""$(dircolors -b)""#), Some("dircolors"));
        assert_eq!(
            command(r#""$(dircolors -b ~/.dircolors)""#),
            Some("dircolors")
        );
        assert_eq!(command("`/usr/bin/dircolors`"), Some("dircolors"));
        assert_eq!(command(r#""$(SHELL=/bin/sh lesspipe)""#), Some("lesspipe"));
    }

    #[test]
    fn anything_else_isnt() {
        for written in [
            "$(/usr/bin/locale-check C.UTF-8)",
            "export EDITOR=vim",
            r#""$(dircolors -b; echo EDITOR=vim)""#,
            r#""$(dircolors -b | sed s/a/b/)""#,
            r#""$(cat dircolors)""#,
            r#""$X""#,
            "",
        ] {
            assert_eq!(recognised(written.as_bytes()), None, "{written}");
        }
    }
}
