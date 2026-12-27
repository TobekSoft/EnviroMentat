//! Checks on what was asked (spec §10, `how-to`): a likely mistake in the name or the value.
//! Each is said beside the answer; none refuses it ([`super::Refused`] does that).

use serde::{Deserialize, Serialize};

use super::Action;
use super::place::{Place, Sources, layers, sure};
use crate::RawText;
use crate::lists::{self, OnDisk};
use crate::masking::is_sensitive;
use crate::model::{Effect, Layer, Location, Origin, Provenance, Var};
use crate::problems::{ProblemKind, name_problems};
use crate::startup::stack::{Elsewhere, Folders, Shell, StartupFile, assemble_beside};

/// Something worth saying about what was asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Check {
    /// The name would have this problem, as the problem list would say (`Path`).
    Name(ProblemKind),
    /// `set` of a list the login fills (`PATH`): it replaces the whole list.
    ReplacesList,
    /// `set` with `$HOME` or `~` in the value, which is kept as text.
    KeptAsText {
        /// What was written: `$HOME`, `${HOME}` or `~`.
        written: String,
        /// The value with the home folder in its place. As secret as the value itself: a
        /// front end masks it when it masks the line.
        instead: RawText,
    },
    /// `set` of a name or value that may be secret (spec §11).
    MayBeSecret,
    /// `unset` of a name the system relies on.
    SystemRelies,
    /// `add` of something that isn't a folder there now, or that couldn't be looked at.
    NoSuchFolder(OnDisk),
    /// `add` of a folder the line `at` adds already.
    AlreadyInList {
        at: Location,
        /// That line is sure to run.
        sure: bool,
        /// Only terminals read that line, so desktop apps don't have the folder yet.
        terminals_only: bool,
    },
}

/// The names whose removal breaks things at once (spec §10).
const RELIED_ON: [&str; 4] = ["HOME", "PATH", "SHELL", "USER"];

/// What is worth saying about `action`, whose line goes at `place`.
pub fn checks(action: &Action, place: &Place, sources: &Sources, folders: Folders) -> Vec<Check> {
    let mut checks = Vec::new();
    match action {
        Action::Set { name, value } => {
            checks.extend(name_checks(name, value, sources, folders));
            let from_login = sources.start.iter().any(|(known, _)| known == name);
            if from_login && lists::kind(name.as_bytes()).is_some() {
                checks.push(Check::ReplacesList);
            }
            checks.extend(kept_as_text(value, sources));
            if is_sensitive(name, &[asked(value)]) {
                checks.push(Check::MayBeSecret);
            }
        }
        Action::Unset { name } => {
            // A mistyped name that is really set is one to unset: only one that isn't was
            // probably meant to be another.
            if *place == Place::NotSet {
                checks.extend(name_checks(name, &RawText::from("x"), sources, folders));
            }
            if RELIED_ON.iter().any(|n| n.as_bytes() == name.as_bytes()) {
                checks.push(Check::SystemRelies);
            }
        }
        Action::Add { name, folder, .. } => {
            // `CreateFolder` says so already.
            if !matches!(place, Place::CreateFolder { .. }) {
                match folders(folder) {
                    OnDisk::Folder => {}
                    other => checks.push(Check::NoSuchFolder(other)),
                }
            }
            checks.extend(already_in_list(name, folder, sources, folders));
        }
    }
    checks
}

/// The value asked for, as a layer that no file has yet.
fn asked(value: &RawText) -> Layer {
    Layer {
        origin: Origin::Profile,
        location: None,
        via: Vec::new(),
        value: Some(value.clone()),
        provenance: Provenance::Parsed,
        doubts: Vec::new(),
        skipped: None,
        effect: Effect::Replaces,
    }
}

/// The name problems there would be with `name` set to `value`, among the names set now.
fn name_checks(name: &RawText, value: &RawText, sources: &Sources, folders: Folders) -> Vec<Check> {
    let mut vars: Vec<Var> = vec![Var::new(name.clone(), vec![asked(value)])];
    let nowhere_else = Elsewhere::new();
    // The last read first, so that its value is the one kept for each name.
    for files in [
        &sources.terminal,
        &sources.login,
        &sources.environment_d,
        &sources.pam,
    ] {
        let set = assemble_beside(
            files,
            &sources.start,
            &nowhere_else,
            Shell::Interactive,
            Some(folders),
        );
        for var in set {
            if var.resolved().is_some() && !vars.iter().any(|known| known.name == var.name) {
                vars.push(var);
            }
        }
    }
    name_problems(&vars)
        .into_iter()
        .map(|problem| problem.kind)
        .filter(|kind| kind.names().contains(&name))
        .map(Check::Name)
        .collect()
}

/// Whether `value` names the home folder the way a shell would fill in, which it won't here:
/// `$HOME` or `${HOME}` anywhere, or `~` where a path starts.
fn kept_as_text(value: &RawText, sources: &Sources) -> Option<Check> {
    let home = sources
        .start
        .iter()
        .find(|(name, _)| name.as_bytes() == b"HOME")
        .and_then(|(_, value)| value.as_ref())?;
    let bytes = value.as_bytes();
    let mut instead = Vec::new();
    let mut written = None;
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        // A path starts at the beginning, or after a list's `:`.
        let path_starts = i == 0 || bytes[i - 1] == b':';
        let ends = |after: Option<&u8>, more: &dyn Fn(u8) -> bool| !after.is_some_and(|&b| more(b));
        let in_name = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        let found = if rest.starts_with(b"${HOME}") {
            Some("${HOME}")
        } else if rest.starts_with(b"$HOME") && ends(rest.get(5), &in_name) {
            Some("$HOME")
        } else if path_starts && rest[0] == b'~' && ends(rest.get(1), &|b| b != b'/' && b != b':') {
            Some("~")
        } else {
            None
        };
        match found {
            Some(reference) => {
                instead.extend_from_slice(home.as_bytes());
                written.get_or_insert(reference);
                i += reference.len();
            }
            None => {
                instead.push(rest[0]);
                i += 1;
            }
        }
    }
    written.map(|written| Check::KeptAsText {
        written: written.to_string(),
        instead: RawText::from(instead),
    })
}

/// The line that adds `folder` to the list `name` already: a sure one if there is one, and
/// one that reaches everything over one only terminals read.
fn already_in_list(
    name: &RawText,
    folder: &RawText,
    sources: &Sources,
    folders: Folders,
) -> Option<Check> {
    let adds = |files: &[StartupFile]| -> Vec<(Location, bool)> {
        let var = Var::new(name.clone(), layers(name, files, &sources.start, folders));
        lists::entries(&var)
            .unwrap_or_default()
            .into_iter()
            .filter(|entry| !entry.unknown && entry.text == *folder)
            .filter_map(|entry| {
                let layer = &var.layers[entry.added_by];
                Some((layer.location.clone()?, sure(layer)))
            })
            .collect()
    };
    let terminal = adds(&sources.terminal);
    let mut found: Vec<Check> = Vec::new();
    for files in [&sources.login, &sources.pam, &sources.environment_d] {
        for (at, sure) in adds(files) {
            // `~/.bashrc`, read by `~/.profile` only in bash: not at a desktop login.
            let terminals_only = terminal.iter().any(|(other, _)| *other == at);
            found.push(Check::AlreadyInList {
                at,
                sure,
                terminals_only,
            });
        }
    }
    found.extend(terminal.into_iter().map(|(at, sure)| Check::AlreadyInList {
        at,
        sure,
        terminals_only: true,
    }));
    // The first of the best: `min_by_key` keeps the earliest of equals, and `false` sorts
    // before `true`.
    found.into_iter().min_by_key(|check| match check {
        Check::AlreadyInList {
            sure,
            terminals_only,
            ..
        } => (*terminals_only, !*sure),
        _ => (true, true),
    })
}

#[cfg(test)]
mod tests {
    use super::super::place::{place, tests::*};
    use super::*;
    use crate::problems::Twin;

    /// The checks when only the folders in `there` exist.
    fn with_folders(action: &Action, sources: &Sources, there: &[&str]) -> Vec<Check> {
        let folders = |path: &RawText| {
            if there.iter().any(|t| t.as_bytes() == path.as_bytes()) {
                OnDisk::Folder
            } else {
                OnDisk::Missing
            }
        };
        let place = place(action, sources, &folders);
        checks(action, &place, sources, &folders)
    }

    fn said(action: &Action) -> Vec<Check> {
        with_folders(action, &stock(), &[])
    }

    fn set_to(name: &str, value: &str) -> Action {
        Action::Set {
            name: name.into(),
            value: value.into(),
        }
    }

    fn twin(name: &str, meant: &str) -> Check {
        Check::Name(ProblemKind::TwinOfSystemName {
            name: name.into(),
            meant: meant.into(),
            how: Twin::Case,
        })
    }

    #[test]
    fn an_ordinary_change_has_nothing_to_say() {
        assert_eq!(said(&set("EDITOR")), []);
        assert_eq!(said(&unset("EDITOR")), []);
        let there = with_folders(&add("PATH", "/opt/x"), &stock(), &["/opt/x"]);
        assert_eq!(there, []);
    }

    #[test]
    fn a_name_like_a_system_name() {
        assert_eq!(said(&set("Path")), [twin("Path", "PATH")]);
        assert_eq!(said(&unset("Path")), [twin("Path", "PATH")]);
        // It is set, so unsetting it is right.
        let sources = account("export Path=/x\n", "");
        assert_eq!(with_folders(&unset("Path"), &sources, &[]), []);
    }

    #[test]
    fn a_name_like_one_already_set() {
        let sources = account("export EDITOR=vim\nexport http_proxy=http://a\n", "");
        let names = vec!["EDITOR".into(), "editor".into()];
        let differs = Check::Name(ProblemKind::DiffersOnlyInCase { names });
        assert_eq!(with_folders(&set("editor"), &sources, &[]), [differs]);
        assert_eq!(with_folders(&set("EDITOR"), &sources, &[]), []);
        let disagrees = Check::Name(ProblemKind::ProxyPairDisagrees {
            lower: "http_proxy".into(),
            upper: "HTTP_PROXY".into(),
        });
        let proxy = |value: &str| with_folders(&set_to("HTTP_PROXY", value), &sources, &[]);
        assert_eq!(proxy("http://b"), [disagrees]);
        assert_eq!(proxy("http://a"), []);
    }

    #[test]
    fn setting_path_replaces_the_list() {
        assert_eq!(said(&set_to("PATH", "/opt/x")), [Check::ReplacesList]);
        // No login fills these, so setting one is a normal thing to do.
        assert_eq!(said(&set_to("MANPATH", "/opt/x")), []);
    }

    #[test]
    fn the_home_folder_isnt_filled_in() {
        for (value, expected) in [
            ("$HOME/x", Some(("$HOME", "/home/u/x"))),
            ("${HOME}/x", Some(("${HOME}", "/home/u/x"))),
            ("~/x", Some(("~", "/home/u/x"))),
            ("~", Some(("~", "/home/u"))),
            ("/a:~/b:$HOME/c", Some(("~", "/a:/home/u/b:/home/u/c"))),
            ("$HOMEPAGE", None),
            ("~sam/x", None),
            ("a~/b", None),
            ("/home/u/x", None),
        ] {
            let expected: Vec<Check> = expected
                .map(|(written, instead)| Check::KeptAsText {
                    written: written.into(),
                    instead: instead.into(),
                })
                .into_iter()
                .collect();
            assert_eq!(said(&set_to("A", value)), expected, "{value}");
        }
    }

    #[test]
    fn a_secret_is_told_by_its_name_or_value() {
        assert_eq!(said(&set("API_TOKEN")), [Check::MayBeSecret]);
        let url = set_to("DB", "postgres://sam:pw@host/db");
        assert_eq!(said(&url), [Check::MayBeSecret]);
        assert_eq!(said(&unset("API_TOKEN")), []);
    }

    #[test]
    fn unsetting_what_the_system_relies_on() {
        for name in RELIED_ON {
            assert_eq!(said(&unset(name)), [Check::SystemRelies], "{name}");
        }
    }

    #[test]
    fn a_folder_that_isnt_there() {
        let missing = Check::NoSuchFolder(OnDisk::Missing);
        assert_eq!(said(&add("PATH", "/opt/x")), [missing]);
        // The answer is to create it: said once.
        assert_eq!(said(&add("PATH", "/home/u/bin")), []);
    }

    #[test]
    fn a_folder_already_in_the_list() {
        let already = |file: &str, line: u32, sure: bool, terminals_only: bool| {
            vec![Check::AlreadyInList {
                at: at(file, line),
                sure,
                terminals_only,
            }]
        };
        let check = |sources: &Sources, folder: &str| {
            with_folders(&add("PATH", folder), sources, &[folder])
        };
        // The stock line, once the folder is there.
        assert_eq!(
            check(&stock(), "/home/u/.local/bin"),
            already(PROFILE, 26, true, false)
        );
        let bashrc = "PATH=\"$PATH:/opt/x\"\n";
        let sources = account(". \"$HOME/.bashrc\"\n", bashrc);
        assert_eq!(check(&sources, "/opt/x"), already(BASHRC, 1, true, true));
        // One that reaches everything is named first.
        let sources = account("PATH=\"/opt/x:$PATH\"\n", bashrc);
        assert_eq!(check(&sources, "/opt/x"), already(PROFILE, 1, true, false));
        assert_eq!(check(&sources, "/opt"), []);
    }
}
