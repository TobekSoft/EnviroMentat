//! Where the line goes (spec §10, `how-to`): at the end of the file, in place of a line
//! that is there already, or nowhere, when something other than a new line does it.

use serde::{Deserialize, Serialize};

use super::desktop::Desktop;
use super::{Action, evals, is_bash_own};
use crate::RawText;
use crate::lists;
use crate::model::{Effect, Layer, Location, SkipReason};
use crate::startup::Parsed;
use crate::startup::stack::{Elsewhere, Folders, Shell, StartupFile, assemble_beside};

/// The startup files that matter to a change, parsed, each group in reading order.
#[derive(Debug, Clone)]
pub struct Sources {
    /// `~/.profile`'s path, whether or not it exists.
    pub profile: RawText,
    /// `~/.bashrc`'s path, whether or not it exists.
    pub bashrc: RawText,
    /// What the desktop login reads: `/etc/profile` and its folder, then `~/.profile`,
    /// even when bash would read `~/.bash_profile` instead (spec §12).
    pub login: Vec<StartupFile>,
    /// `~/.bash_profile` or `~/.bash_login`, when bash reads it in place of `~/.profile`
    /// and it doesn't read `~/.profile` in turn: a terminal that starts a login shell
    /// doesn't get what `~/.profile` sets.
    pub instead: Option<StartupFile>,
    /// What a new terminal window reads: `/etc/bash.bashrc`, then `~/.bashrc`.
    pub terminal: Vec<StartupFile>,
    /// What PAM reads.
    pub pam: Vec<StartupFile>,
    /// What systemd's user manager reads.
    pub environment_d: Vec<StartupFile>,
    /// What the desktop login runs after `login`. `None`: no desktop on this system.
    pub desktop: Option<Desktop>,
    /// What the login sets before the first file: each name, with its value if known.
    pub start: Vec<(RawText, Option<RawText>)>,
}

/// What to do in which file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    /// Add the line at the end of `file`, after `also_set`: the file's other lines that
    /// set the name outright, so the user knows of them.
    AtEnd {
        file: RawText,
        /// Above this line instead, the first that can end the file: a `return`, an `exec`,
        /// or a block or quote that is never closed. A line after it may never run.
        above: Option<Location>,
        also_set: Vec<Location>,
    },
    /// Write the line in place of this one, which sets the name already.
    Change { at: Location },
    /// Delete this line, the only one that sets the name; no new line is needed.
    Delete { at: Location },
    /// `add` of a folder the line `at` already adds, once the folder is there: create it.
    CreateFolder { at: Location },
    /// `unset` of a name set here, in `environment.d`: an `unset` in `~/.profile` wouldn't
    /// reach every app, so it is changed there.
    EnvironmentD { at: Location },
    /// `unset` of a name no file read here sets, nor the login.
    NotSet,
}

/// Where `action`'s line goes, given what the files do now. `folders` looks whether a
/// folder a line checks for is there.
pub fn place(action: &Action, sources: &Sources, folders: Folders) -> Place {
    let (Action::Set { name, .. } | Action::Unset { name } | Action::Add { name, .. }) = action;
    // bash's own settings go in the file terminals read, the rest where the login reads.
    let (file, group) = if is_bash_own(name) {
        (&sources.bashrc, &sources.terminal)
    } else {
        (&sources.profile, &sources.login)
    };
    let find = |files: &[StartupFile]| layers(name, files, &sources.start, folders);
    // The file's own lines, not those of the files it reads, nor of an earlier file that
    // reads it (Ubuntu's byobu reads `~/.profile`).
    let own: Vec<Layer> = find(group)
        .into_iter()
        .filter(|layer| layer.via.is_empty() && in_file(layer, file))
        .collect();
    let above = parsed_file(group, file)
        .and_then(|parsed| match is_bash_own(name) {
            true => parsed.stops_at,
            // The desktop's login isn't interactive, so a check for that ends it there.
            false => parsed
                .stops_at
                .into_iter()
                .chain(parsed.interactive_from)
                .min(),
        })
        .map(|line| Location {
            file: file.clone(),
            line: Some(line),
        });
    let before_the_stop = |at: &Location| above.as_ref().is_none_or(|stop| at.line < stop.line);
    let at_end = || Place::AtEnd {
        file: file.clone(),
        above: above.clone(),
        also_set: own
            .iter()
            .filter(|layer| layer.effect.is_replaces())
            .filter_map(|layer| layer.location.clone())
            .filter(before_the_stop)
            .collect(),
    };
    // Nothing else is on the line, and the value ends there, so it can be changed or
    // deleted without touching another setting.
    let alone = |at: &Location| {
        [
            sources.login.as_slice(),
            sources.instead.as_slice(),
            &sources.terminal,
        ]
        .into_iter()
        .find_map(|files| parsed_file(files, &at.file))
        .is_some_and(|parsed| {
            at.line
                .is_some_and(|line| !parsed.shared_lines.contains(&line))
        })
    };

    // An `eval` may set other names too, so it isn't a line to change or delete.
    let is_eval = |layer: &Layer| {
        let at = layer.location.as_ref();
        [&sources.login, &sources.terminal]
            .iter()
            .any(|files| at.is_some_and(|at| evals::command(files, at, name).is_some()))
    };

    match action {
        Action::Set { .. } => match own.as_slice() {
            // The only line, sure to run, and it sets a value outright.
            [only]
                if sure(only)
                    && !is_eval(only)
                    && only.effect.is_replaces()
                    && only.value.is_some() =>
            {
                match &only.location {
                    Some(at) if alone(at) && before_the_stop(at) => {
                        Place::Change { at: at.clone() }
                    }
                    _ => at_end(),
                }
            }
            _ => at_end(),
        },
        Action::Add { folder, .. } => own
            .iter()
            .find(|layer| waits_for(layer, name, folder))
            .and_then(|layer| layer.location.clone())
            .map_or_else(at_end, |at| Place::CreateFolder { at }),
        Action::Unset { .. } => {
            let sets = |layer: &Layer| layer.value.is_some();
            if let Some(at) = find(&sources.environment_d)
                .into_iter()
                // The last one read decides; one passed over changes nothing.
                .rfind(|layer| sets(layer) && layer.skipped.is_none())
                .and_then(|layer| layer.location)
            {
                return Place::EnvironmentD { at };
            }
            // Every line that sets the name, wherever it is, each once: a file may be read
            // several times (`~/.bashrc` by `~/.profile`, and by a terminal window).
            let mut setters: Vec<Layer> = Vec::new();
            for files in [
                sources.pam.as_slice(),
                &sources.login,
                // An `Option` as a slice: of one, or of none.
                sources.instead.as_slice(),
                &sources.terminal,
            ] {
                for layer in find(files).into_iter().filter(sets) {
                    if !setters.iter().any(|seen| seen.location == layer.location) {
                        setters.push(layer);
                    }
                }
            }
            let instead = sources.instead.as_ref().map(|file| &file.path);
            let from_login = sources.start.iter().any(|(set, _)| set == name);
            match setters.as_slice() {
                _ if from_login => at_end(),
                [] => Place::NotSet,
                [only]
                    if sure(only)
                        && !is_eval(only)
                        && [Some(&sources.profile), Some(&sources.bashrc), instead]
                            .into_iter()
                            .flatten()
                            .any(|file| in_file(only, file)) =>
                {
                    match &only.location {
                        Some(at) if alone(at) => Place::Delete { at: at.clone() },
                        _ => at_end(),
                    }
                }
                _ => at_end(),
            }
        }
    }
}

/// The layers of `name` in `files`. It counts as exported from the start, so that a plain
/// assignment, which the views leave out, is a layer too: once a line exports the name,
/// it changes what programs get (spec §10). What a recognised `eval` sets is there too.
pub(super) fn layers(
    name: &RawText,
    files: &[StartupFile],
    start: &[(RawText, Option<RawText>)],
    folders: Folders,
) -> Vec<Layer> {
    let mut start = start.to_vec();
    if !start.iter().any(|(known, _)| known == name) {
        start.push((name.clone(), None));
    }
    let nowhere_else = Elsewhere::new();
    let files = evals::as_assignments(files, name);
    assemble_beside(
        &files,
        &start,
        &nowhere_else,
        Shell::Interactive,
        Some(folders),
    )
    .into_iter()
    .find(|var| var.name == *name)
    .map_or_else(Vec::new, |var| var.layers)
}

/// What the parser found in the file at `path`, among `files` and those they read.
fn parsed_file<'a>(files: &'a [StartupFile], path: &RawText) -> Option<&'a Parsed> {
    files.iter().find_map(|file| {
        if file.path == *path {
            return Some(&file.parsed);
        }
        file.sources
            .iter()
            .filter_map(|source| source.file.as_ref())
            .find_map(|read| parsed_file(std::slice::from_ref(read), path))
    })
}

fn in_file(layer: &Layer, file: &RawText) -> bool {
    layer.location.as_ref().is_some_and(|at| at.file == *file)
}

/// Whether the layer's line is sure to run. Doubts about its value don't matter here: the
/// line is the user's to change either way.
pub(super) fn sure(layer: &Layer) -> bool {
    layer.sure_to_run()
}

/// Whether the layer's line adds `folder` to the list `name`, and doesn't run only because
/// that folder isn't there: the stock `~/.profile`'s lines for `~/bin` and `~/.local/bin`.
fn waits_for(layer: &Layer, name: &RawText, folder: &RawText) -> bool {
    let Some(SkipReason::NoFolder { path, .. }) = &layer.skipped else {
        return false;
    };
    let Effect::Adds { before, after } = &layer.effect else {
        return false;
    };
    let adds = |text: &RawText, in_front: bool| {
        lists::added(name, text, in_front, false).is_some_and(|added| added.contains(folder))
    };
    path == folder && (adds(before, true) || adds(after, false))
}

// `pub(super)`: the tests of what is read after the line use the same accounts.
#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::lists::OnDisk;
    use crate::startup::stack::Source;
    use crate::startup::{environment_d, shell};
    use crate::{
        model::{Origin, Sourced},
        startup::Parsed,
    };

    pub const PROFILE: &str = "/home/u/.profile";
    pub const BASHRC: &str = "/home/u/.bashrc";
    // The files a new account gets, the same on Ubuntu 24.04 and Mint 22.3.
    const STOCK_PROFILE: &str =
        include_str!("../../../../fixtures/linuxmint/tree/etc/skel/.profile");
    const STOCK_BASHRC: &str = include_str!("../../../../fixtures/linuxmint/tree/etc/skel/.bashrc");

    fn file(origin: Origin, path: &str, parsed: Parsed) -> StartupFile {
        StartupFile::new(origin, RawText::from(path), parsed)
    }

    /// A shell file; with `reads`, its first `. file` line reads that one.
    pub fn shell_file(path: &str, text: &str, reads: Option<StartupFile>) -> StartupFile {
        let mut read = file(Origin::Profile, path, shell::parse(text.as_bytes()));
        if let Some(inner) = reads {
            let source = read.parsed.statements.iter().find_map(|s| match s {
                crate::startup::Statement::Source { written, line, .. } => Some(Source {
                    line: *line,
                    written: written.clone(),
                    path: inner.path.clone(),
                    outcome: Sourced::Followed,
                    file: Some(inner.clone()),
                }),
                _ => None,
            });
            read.sources.push(source.expect("a `. file` line"));
        }
        read
    }

    /// An account with this `~/.profile`, reading this `~/.bashrc` if it has a line for it.
    pub fn account(profile: &str, bashrc: &str) -> Sources {
        let bashrc = shell_file(BASHRC, bashrc, None);
        let reads = profile.contains(". \"$HOME/.bashrc\"");
        Sources {
            profile: PROFILE.into(),
            bashrc: BASHRC.into(),
            login: vec![shell_file(PROFILE, profile, reads.then(|| bashrc.clone()))],
            instead: None,
            terminal: vec![bashrc],
            pam: Vec::new(),
            environment_d: Vec::new(),
            desktop: None,
            start: vec![
                ("HOME".into(), Some("/home/u".into())),
                ("PATH".into(), None),
            ],
        }
    }

    pub fn stock() -> Sources {
        account(STOCK_PROFILE, STOCK_BASHRC)
    }

    /// Where the line goes when none of the folders the files check for is there.
    fn no_folders(action: &Action, sources: &Sources) -> Place {
        place(action, sources, &|_| OnDisk::Missing)
    }

    pub fn set(name: &str) -> Action {
        Action::Set {
            name: name.into(),
            value: "new".into(),
        }
    }

    pub fn unset(name: &str) -> Action {
        Action::Unset { name: name.into() }
    }

    pub fn add(name: &str, folder: &str) -> Action {
        Action::Add {
            name: name.into(),
            folder: folder.into(),
            at_end: false,
        }
    }

    pub fn at(file: &str, line: u32) -> Location {
        Location {
            file: file.into(),
            line: Some(line),
        }
    }

    fn at_end(file: &str, also_set: &[u32]) -> Place {
        Place::AtEnd {
            file: file.into(),
            above: None,
            also_set: also_set.iter().map(|&line| at(file, line)).collect(),
        }
    }

    #[test]
    fn a_new_name_goes_at_the_end_of_profile() {
        assert_eq!(no_folders(&set("EDITOR"), &stock()), at_end(PROFILE, &[]));
        // No ~/.profile yet: the same file, to be created.
        let mut none = stock();
        none.login.clear();
        assert_eq!(no_folders(&set("EDITOR"), &none), at_end(PROFILE, &[]));
    }

    #[test]
    fn the_only_line_that_sets_it_is_changed() {
        for line in ["export EDITOR=vim", "EDITOR=vim", "export EDITOR=$VISUAL"] {
            let sources = account(&format!("# mine\n{line}\n"), "");
            let expected = Place::Change { at: at(PROFILE, 2) };
            assert_eq!(no_folders(&set("EDITOR"), &sources), expected, "{line}");
        }
    }

    #[test]
    fn a_line_that_may_not_run_or_one_of_several_stays_and_is_named() {
        let maybe = "if [ -n \"$X\" ]; then\n  export EDITOR=vim\nfi\n";
        assert_eq!(
            no_folders(&set("EDITOR"), &account(maybe, "")),
            at_end(PROFILE, &[2])
        );
        let twice = "export EDITOR=vim\nexport EDITOR=nano\n";
        assert_eq!(
            no_folders(&set("EDITOR"), &account(twice, "")),
            at_end(PROFILE, &[1, 2])
        );
    }

    #[test]
    fn a_line_that_holds_more_than_the_setting_stays() {
        for profile in [
            "export AAA=1 BBB=2\n",
            "export AAA=1; echo hello\n",
            "AAA=1 BBB=2\n",
            "export AAA=\"one\ntwo\"\n",
            "export BBB=\"one\ntwo\" AAA=1\n",
            "export \\\n  AAA=1\n",
        ] {
            let sources = account(profile, "");
            for action in [set("AAA"), unset("AAA")] {
                let place = no_folders(&action, &sources);
                let Place::AtEnd { also_set, .. } = &place else {
                    panic!("{profile}: {place:?}");
                };
                assert_eq!(also_set.len(), 1, "{profile}");
            }
        }
        // One of its own, whatever is on the other lines.
        let sources = account(
            "echo a; echo b\nexport AAA=1 # mine\nexport B=\"x\ny\"\n",
            "",
        );
        let expected = Place::Change { at: at(PROFILE, 2) };
        assert_eq!(no_folders(&set("AAA"), &sources), expected);
    }

    #[test]
    fn a_line_at_the_end_isnt_put_where_it_never_runs() {
        for (profile, above) in [
            ("export X=1\nreturn\n", 2),
            ("export X=1\n[ -x /usr/bin/fish ] &&\n  exec fish\n", 2),
            (
                "# mine\nif [ -n \"$SSH\" ]; then\n  echo\n  exit 0\nfi\n",
                2,
            ),
            ("export X=1\n\nif true; then\n  echo\n", 3),
            (
                "export X=1\ncase $- in\n  *i*) ;;\n  *) return ;;\nesac\n",
                2,
            ),
            ("export X=1\nexport Y=\"open\n", 2),
        ] {
            let expected = Place::AtEnd {
                file: PROFILE.into(),
                above: Some(at(PROFILE, above)),
                also_set: Vec::new(),
            };
            let sources = account(profile, "");
            assert_eq!(no_folders(&set("AAA"), &sources), expected, "{profile}");
            assert_eq!(
                no_folders(&add("PATH", "/opt/x"), &sources),
                expected,
                "{profile}"
            );
        }
        // These end nothing.
        for profile in [
            "exec 2>/dev/null\n",
            "(exit 1)\n",
            "f() {\n  return 1\n}\nf\n",
        ] {
            let sources = account(profile, "");
            assert_eq!(no_folders(&set("AAA"), &sources), at_end(PROFILE, &[]));
        }
    }

    #[test]
    fn a_line_in_a_file_profile_reads_isnt_its_own() {
        let sources = account(". \"$HOME/.bashrc\"\n", "export EDITOR=vim\n");
        assert_eq!(no_folders(&set("EDITOR"), &sources), at_end(PROFILE, &[]));
    }

    #[test]
    fn a_profile_read_by_an_earlier_file_too_counts_once() {
        let mut sources = account("export EDITOR=vim\n", "");
        let launch = shell_file(
            "/usr/bin/byobu-launch",
            ". ~/.profile\n",
            Some(sources.login[0].clone()),
        );
        sources.login.insert(0, launch);
        let expected = Place::Change { at: at(PROFILE, 1) };
        assert_eq!(no_folders(&set("EDITOR"), &sources), expected);
        let expected = Place::Delete { at: at(PROFILE, 1) };
        assert_eq!(no_folders(&unset("EDITOR"), &sources), expected);
    }

    #[test]
    fn bash_own_settings_go_in_bashrc() {
        assert_eq!(
            no_folders(&set("HISTSIZE"), &stock()),
            Place::Change { at: at(BASHRC, 19) }
        );
        assert_eq!(
            no_folders(&set("HISTTIMEFORMAT"), &stock()),
            at_end(BASHRC, &[])
        );
        // The stock file sets the prompt in an `if`, both ways.
        assert_eq!(no_folders(&set("PS1"), &stock()), at_end(BASHRC, &[60, 62]));
    }

    #[test]
    fn add_is_always_a_new_line() {
        let sources = account("export PATH=\"/opt/x:$PATH\"\n", "");
        assert_eq!(
            no_folders(&add("PATH", "/opt/y"), &sources),
            at_end(PROFILE, &[])
        );
        // One that sets the whole list stays too, and is named.
        let sources = account("export MANPATH=/opt/man\n", "");
        assert_eq!(
            no_folders(&add("MANPATH", "/opt/y"), &sources),
            at_end(PROFILE, &[1])
        );
    }

    #[test]
    fn a_folder_the_stock_profile_waits_for_only_needs_creating() {
        let wanted = |line| Place::CreateFolder {
            at: at(PROFILE, line),
        };
        let stock = stock();
        assert_eq!(no_folders(&add("PATH", "/home/u/bin"), &stock), wanted(21));
        assert_eq!(
            no_folders(&add("PATH", "/home/u/.local/bin"), &stock),
            wanted(26)
        );
        assert_eq!(
            no_folders(&add("PATH", "/home/u/other"), &stock),
            at_end(PROFILE, &[])
        );
        // The folder is there, so the line runs: nothing waits.
        assert_eq!(
            place(&add("PATH", "/home/u/bin"), &stock, &|_| OnDisk::Folder),
            at_end(PROFILE, &[])
        );
    }

    #[test]
    fn unset_deletes_the_only_line() {
        let sources = account("\nexport EDITOR=vim\n", "");
        let expected = Place::Delete { at: at(PROFILE, 2) };
        assert_eq!(no_folders(&unset("EDITOR"), &sources), expected);
        // In ~/.bashrc, which ~/.profile reads too: one line, though read twice.
        let sources = account(". \"$HOME/.bashrc\"\n", "export EDITOR=vim\n");
        let expected = Place::Delete { at: at(BASHRC, 1) };
        assert_eq!(no_folders(&unset("EDITOR"), &sources), expected);
    }

    #[test]
    fn unset_is_a_line_when_something_else_sets_it_too() {
        let mut sources = account("export EDITOR=vim\n", "");
        let earlier = shell_file("/etc/profile", "export EDITOR=nano\n", None);
        sources.login.insert(0, earlier);
        assert_eq!(
            no_folders(&unset("EDITOR"), &sources),
            at_end(PROFILE, &[1])
        );
        // Only a system file: the line still goes in the user's own.
        sources.login.pop();
        assert_eq!(no_folders(&unset("EDITOR"), &sources), at_end(PROFILE, &[]));
        // The login sets it, whatever the files do.
        assert_eq!(no_folders(&unset("HOME"), &stock()), at_end(PROFILE, &[]));
    }

    #[test]
    fn unset_of_a_name_nothing_sets_needs_no_line() {
        assert_eq!(no_folders(&unset("EDITOR"), &stock()), Place::NotSet);
    }

    #[test]
    fn an_eval_isnt_a_line_to_change_or_delete() {
        let sources = account("eval \"$(lesspipe)\"\n", "");
        assert_eq!(
            no_folders(&set("LESSOPEN"), &sources),
            at_end(PROFILE, &[1])
        );
        assert_eq!(
            no_folders(&unset("LESSOPEN"), &sources),
            at_end(PROFILE, &[1])
        );
    }

    #[test]
    fn unset_points_to_environment_d() {
        let mut sources = account("export EDITOR=vim\n", "");
        let path = "/home/u/.config/environment.d/50-mine.conf";
        sources.environment_d = vec![file(
            Origin::EnvironmentD,
            path,
            environment_d::parse(b"EDITOR=nano\n"),
        )];
        let expected = Place::EnvironmentD { at: at(path, 1) };
        assert_eq!(no_folders(&unset("EDITOR"), &sources), expected);
    }
}
