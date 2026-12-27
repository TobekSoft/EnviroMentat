//! What is read after the line (spec §10, `how-to`, whether it will win): lines that set
//! the name again, and what couldn't be checked.

use serde::{Deserialize, Serialize};

use super::desktop::{self, AfterInDesktop};
use super::place::{Place, Sources, layers, sure};
use super::{Action, evals, is_bash_own};
use crate::RawText;
use crate::model::{Layer, Location, NotChecked};
use crate::startup::stack::{Folders, StartupFile, not_checked};

/// What is read after the line. All empty: nothing this app reads sets the name again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct After {
    /// Lines read later at the same login (or, for bash's own settings, in the same
    /// terminal): they win everywhere the line would.
    pub later: Vec<Again>,
    /// Lines only terminals read, after taking the desktop's value: terminals keep theirs.
    pub terminals: Vec<Again>,
    /// `eval` lines read later that may set anything.
    pub evals: Vec<Location>,
    /// Files read later that the app didn't read.
    pub not_checked: Vec<NotChecked>,
    /// What the desktop login runs later. `None`: no desktop on this system, so the answer
    /// is about terminals only.
    pub desktop: Option<AfterInDesktop>,
}

/// A line that sets the name again, or unsets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Again {
    pub at: Location,
    /// The `. file` lines that lead there, outermost first.
    pub via: Vec<Location>,
    pub does: Does,
    /// The line is sure to run. If not, it may set the name again.
    pub sure: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Does {
    Sets,
    Unsets,
    /// Sets it through `eval`, running what this command prints (`dircolors`).
    SetsThrough(String),
}

/// Which lines of a group of files come after the change. The file changed is always the
/// last of its group.
#[derive(Debug, Clone, Copy)]
enum Since<'a> {
    Nothing,
    /// The change is at this line.
    Line(&'a Location),
    Everything,
}

impl Since<'_> {
    /// Whether a line reached through `via` comes after the change: the first step on the
    /// way to it is what counts.
    fn covers(self, via: &[Location], at: &Location) -> bool {
        match self {
            Since::Nothing => false,
            Since::Everything => true,
            Since::Line(changed) => {
                let first = via.first().unwrap_or(at);
                first.file == changed.file && first.line > changed.line
            }
        }
    }
}

/// What is read after `action`'s line once it is at `place`.
pub fn after(action: &Action, place: &Place, sources: &Sources, folders: Folders) -> After {
    let (Action::Set { name, .. } | Action::Unset { name } | Action::Add { name, .. }) = action;
    let own_file = match place {
        // What comes below the new line may still run.
        Place::AtEnd {
            above: Some(at), ..
        } => Since::Line(at),
        Place::AtEnd { .. } | Place::Delete { .. } | Place::NotSet => Since::Nothing,
        Place::Change { at } | Place::CreateFolder { at } => Since::Line(at),
        // The user manager starts before the login's own files are read.
        Place::EnvironmentD { .. } => Since::Everything,
    };
    // A terminal reads all its files after `~/.profile`'s; bash's own settings are in the
    // terminal's own file.
    let (login, terminal) = if is_bash_own(name) {
        (Since::Nothing, own_file)
    } else {
        (own_file, Since::Everything)
    };

    let set_again = |files: &[StartupFile], from: Since| -> Vec<Again> {
        let mut again: Vec<Again> = Vec::new();
        for layer in layers(name, files, &sources.start, folders) {
            let Some(at) = &layer.location else { continue };
            let deleted = matches!(place, Place::Delete { at: gone } if gone == at);
            if layer.skipped.is_some()
                || deleted
                || !from.covers(&layer.via, at)
                || !undoes(action, &layer)
            {
                continue;
            }
            let line = Again {
                at: at.clone(),
                via: layer.via.clone(),
                does: does(name, files, &layer, at),
                sure: sure(&layer),
            };
            // Lines before one that is sure to run don't matter any more.
            if line.sure {
                again.clear();
            }
            if !again.contains(&line) {
                again.push(line);
            }
        }
        again
    };
    let terminals = set_again(&sources.terminal, terminal);
    let mut later = set_again(&sources.login, login);
    // `~/.bashrc`, which the stock `~/.profile` reads only in bash: said once, for
    // terminals, since the desktop login doesn't read it (spec §12).
    later.retain(|line| !terminals.iter().any(|other| other.at == line.at));

    let mut after = After {
        later,
        desktop: sources
            .desktop
            .as_ref()
            .map(|found| desktop::after(action, found)),
        ..After::default()
    };
    for (files, from) in [(&sources.login, login), (&sources.terminal, terminal)] {
        for layer in layers(&evals::UNKNOWN.into(), files, &sources.start, folders) {
            if let Some(at) = &layer.location
                && layer.skipped.is_none()
                && from.covers(&layer.via, at)
                && !after.evals.contains(at)
            {
                after.evals.push(at.clone());
            }
        }
        for mut unread in not_checked(files) {
            let direct = unread.reached.is_empty();
            unread
                .reached
                .retain(|steps| steps.last().is_some_and(|at| from.covers(steps, at)));
            // A file read directly can only be before the change in its own group.
            let after_it = if direct {
                matches!(from, Since::Everything)
            } else {
                !unread.reached.is_empty()
            };
            if after_it && !after.not_checked.iter().any(|f| f.path == unread.path) {
                after.not_checked.push(unread);
            }
        }
    }
    // For bash's own settings, the terminal's lines are the same shell's.
    if is_bash_own(name) {
        after.later = terminals;
    } else {
        after.terminals = terminals;
    }
    after
}

/// Whether the layer's line, read later, undoes what was asked: setting the name outright
/// or unsetting it, or, after an `unset`, setting it in any way. A line that adds to a
/// value keeps it.
fn undoes(action: &Action, layer: &Layer) -> bool {
    match action {
        Action::Set { .. } | Action::Add { .. } => layer.effect.is_replaces(),
        Action::Unset { .. } => layer.value.is_some(),
    }
}

fn does(name: &RawText, files: &[StartupFile], layer: &Layer, at: &Location) -> Does {
    match (evals::command(files, at, name), &layer.value) {
        (Some(command), _) => Does::SetsThrough(command.to_string()),
        (None, Some(_)) => Does::Sets,
        (None, None) => Does::Unsets,
    }
}

#[cfg(test)]
mod tests {
    use super::super::place::{place, tests::*};
    use super::*;
    use crate::lists::OnDisk;
    use crate::model::Sourced;
    use crate::startup::stack::Source;

    /// What is read after the line, once it is where it goes.
    fn after_it(action: &Action, sources: &Sources) -> After {
        let nothing_there = |_: &RawText| OnDisk::Missing;
        let place = place(action, sources, &nothing_there);
        after(action, &place, sources, &nothing_there)
    }

    /// The lines in short form: "line", with `?` when it may not run and what it does when
    /// that isn't plainly setting it.
    fn short(lines: &[Again]) -> Vec<String> {
        lines
            .iter()
            .map(|again| {
                let does = match &again.does {
                    Does::Sets => String::new(),
                    Does::Unsets => " unsets".into(),
                    Does::SetsThrough(command) => format!(" {command}"),
                };
                let sure = if again.sure { "" } else { "?" };
                format!("{}{sure}{does}", again.at.line.unwrap())
            })
            .collect()
    }

    #[test]
    fn nothing_in_the_stock_files_sets_editor_again() {
        assert_eq!(after_it(&set("EDITOR"), &stock()), After::default());
        assert_eq!(after_it(&add("PATH", "/opt/x"), &stock()), After::default());
    }

    #[test]
    fn the_stock_evals_set_their_names_in_terminals() {
        let after = after_it(&set("LS_COLORS"), &stock());
        assert_eq!(short(&after.terminals), ["77? dircolors"]);
        assert_eq!(after.later, []);
        for name in ["LESSOPEN", "LESSCLOSE"] {
            let after = after_it(&set(name), &stock());
            assert_eq!(short(&after.terminals), ["31? lesspipe"]);
        }
    }

    #[test]
    fn terminals_keep_what_bashrc_sets() {
        // Said once, though ~/.profile reads ~/.bashrc too.
        let profile = "export EDITOR=vim\n. \"$HOME/.bashrc\"\n";
        for line in ["export EDITOR=nano", "EDITOR=nano"] {
            let after = after_it(&set("EDITOR"), &account(profile, line));
            assert_eq!(short(&after.terminals), ["1"], "{line}");
            assert_eq!(after.later, [], "{line}");
        }
        let after = after_it(&set("EDITOR"), &account("", "unset EDITOR\n"));
        assert_eq!(short(&after.terminals), ["1 unsets"]);
    }

    #[test]
    fn only_the_last_sure_line_and_the_doubtful_ones_after_it_count() {
        let bashrc = "EDITOR=a\nEDITOR=b\nif [ -n \"$X\" ]; then\n  EDITOR=c\nfi\n";
        let after = after_it(&set("EDITOR"), &account("", bashrc));
        assert_eq!(short(&after.terminals), ["2", "4?"]);
    }

    #[test]
    fn a_line_that_adds_keeps_the_value_but_undoes_an_unset() {
        let sources = account("", "MANPATH=\"$MANPATH:/opt/man\"\n");
        assert_eq!(after_it(&set("MANPATH"), &sources), After::default());
        let mut two = account("export MANPATH=/a\n", "MANPATH=\"$MANPATH:/opt/man\"\n");
        assert_eq!(short(&after_it(&unset("MANPATH"), &two).terminals), ["1"]);
        two.terminal.clear();
        assert_eq!(after_it(&unset("MANPATH"), &two), After::default());
    }

    #[test]
    fn a_file_profile_reads_after_the_changed_line_wins() {
        let mut sources = account("", "");
        let env = shell_file("/home/u/.config/env", "\n\nexport EDITOR=nano\n", None);
        let text = "export EDITOR=vim\n. ~/.config/env\n";
        sources.login = vec![shell_file(PROFILE, text, Some(env.clone()))];
        let after = after_it(&set("EDITOR"), &sources);
        assert_eq!(short(&after.later), ["3"]);
        assert_eq!(after.later[0].via, [at(PROFILE, 2)]);
        // Read before the changed line, it changes nothing.
        let text = ". ~/.config/env\nexport EDITOR=vim\n";
        sources.login = vec![shell_file(PROFILE, text, Some(env))];
        assert_eq!(after_it(&set("EDITOR"), &sources), After::default());
    }

    #[test]
    fn bash_own_settings_look_at_the_rest_of_bashrc() {
        let sources = account("export HISTSIZE=9\n", "HISTSIZE=1\n. ~/.more\n");
        assert_eq!(after_it(&set("HISTSIZE"), &sources), After::default());
        let mut sources = sources;
        let more = shell_file("/home/u/.more", "HISTSIZE=2\n", None);
        let text = "HISTSIZE=1\n. ~/.more\n";
        sources.terminal = vec![shell_file(BASHRC, text, Some(more))];
        let after = after_it(&set("HISTSIZE"), &sources);
        assert_eq!(short(&after.later), ["1"]);
        assert_eq!(after.terminals, []);
    }

    #[test]
    fn other_evals_are_not_checked_unless_they_come_before() {
        let sources = account("eval \"$(tool env)\"\n", "\neval \"$(other env)\"\n");
        let after = after_it(&set("EDITOR"), &sources);
        assert_eq!(after.evals, [at(BASHRC, 2)]);
        assert_eq!(after.terminals, []);
        // In a function nobody calls, it never runs.
        let sources = account("", "f() {\n  eval \"$1\"\n}\n");
        assert_eq!(after_it(&set("EDITOR"), &sources), After::default());
    }

    #[test]
    fn a_file_not_followed_is_not_checked_unless_it_comes_before() {
        let not_followed = |mut file: StartupFile, line: u32| {
            file.sources.push(Source {
                line,
                written: b"$X".to_vec(),
                path: "$X".into(),
                outcome: Sourced::PathNotKnown,
                file: None,
            });
            file
        };
        let mut sources = account("", "");
        sources.terminal = vec![not_followed(shell_file(BASHRC, ". $X\n", None), 1)];
        let after = after_it(&set("EDITOR"), &sources);
        assert_eq!(after.not_checked.len(), 1);
        assert_eq!(after.not_checked[0].reached, [vec![at(BASHRC, 1)]]);

        let mut sources = account("", "");
        let text = "export EDITOR=vim\n. $X\n";
        sources.login = vec![not_followed(shell_file(PROFILE, text, None), 2)];
        assert_eq!(after_it(&set("EDITOR"), &sources).not_checked.len(), 1);
        // A new line goes at the end, after it.
        assert_eq!(after_it(&set("OTHER"), &sources), After::default());
    }

    #[test]
    fn the_deleted_line_isnt_said_to_set_it_again() {
        let sources = account("", "export EDITOR=vim\n");
        assert_eq!(after_it(&unset("EDITOR"), &sources), After::default());
    }
}
