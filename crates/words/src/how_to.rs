//! The words for how to change a setting (spec §10, `how-to`). Paths are given whole: the
//! view writes the home folder as `~`, except where the words show what to type.

use enviromentat_core::RawText;
use enviromentat_core::how_to::after::{Again, Does};
use enviromentat_core::how_to::checks::Check;
use enviromentat_core::how_to::place::Place;
use enviromentat_core::how_to::{Asked, Do, Refused};
use enviromentat_core::lists::OnDisk;
use enviromentat_core::model::{Location, NotChecked};
use enviromentat_core::problems::ProblemKind;

use crate::{FluentValue, file_not_checked, get, join_list, problem, text};

/// A file and line, as "`~/.profile` line 31".
pub(crate) fn line_of(at: &Location) -> String {
    match at.line {
        Some(line) => get(
            "how-line",
            &[("file", text(&at.file)), ("line", line.into())],
        ),
        None => format!("`{}`", at.file.to_string_lossy()),
    }
}

fn asked_id(asked: Asked) -> FluentValue<'static> {
    let id = match asked {
        Asked::Set => "set",
        Asked::Unset => "unset",
        Asked::Add => "add",
    };
    id.into()
}

/// What the steps are for. `bash_own`: a setting of bash itself.
pub fn title(asked: Asked, name: &RawText, folder: Option<&RawText>, bash_own: bool) -> String {
    let id = match asked {
        Asked::Set if bash_own => "how-title-bash",
        Asked::Set => "how-title-set",
        Asked::Unset => "how-title-unset",
        Asked::Add => "how-title-add",
    };
    let folder = text(folder.unwrap_or(&RawText::default()));
    get(id, &[("name", text(name)), ("folder", folder)])
}

/// Why there is nothing to do, for the places that have no steps.
pub fn no_steps(place: &Place, name: &RawText) -> String {
    let name = ("name", text(name));
    match place {
        Place::EnvironmentD { at } => get(
            "how-environment-d-system",
            &[("line-of", line_of(at).into()), name],
        ),
        _ => get("how-not-set", &[name]),
    }
}

/// A step's sentence. `desktop`: this system has one.
pub fn step(step: &Do, name: &RawText, folder: Option<&RawText>, desktop: bool) -> String {
    let name = ("name", text(name));
    let at_line = |at: &Location| ("line-of", FluentValue::from(line_of(at)));
    match step {
        Do::OpenFile(file) => get("how-step-open", &[("file", text(file))]),
        Do::CreateFile(file) => get("how-step-create", &[("file", text(file))]),
        Do::AddLine => get("how-step-add-line", &[]),
        Do::AddLineAbove(at) => get("how-step-add-line-above", &[at_line(at)]),
        Do::OnlyLine => get("how-step-only-line", &[]),
        Do::ChangeLine(at) => get("how-step-change-line", &[at_line(at)]),
        Do::DeleteLine(at) => get("how-step-delete-line", &[at_line(at), name]),
        Do::CreateFolder(at) => {
            let folder = text(folder.unwrap_or(&RawText::default()));
            get(
                "how-step-create-folder",
                &[("folder", folder), at_line(at), name],
            )
        }
        Do::LogOutAndIn if desktop => get("how-step-log-in-desktop", &[]),
        Do::LogOutAndIn => get("how-step-log-in", &[]),
        Do::OpenNewTerminal => get("how-step-new-terminal", &[]),
        Do::Check => get("how-step-check", &[]),
    }
}

/// Why there is no line. Never holds the value.
pub fn refused(why: Refused, name: &RawText, home: &RawText) -> String {
    let id = match why {
        Refused::NotAName => "how-refused-not-a-name",
        Refused::ReadOnly => "how-refused-read-only",
        Refused::ControlCharacter => "how-refused-control-character",
        Refused::NotAList => "how-refused-not-a-list",
        Refused::NotAFullPath => "how-refused-not-a-full-path",
        Refused::HoldsSeparator => "how-refused-holds-separator",
        Refused::FrontOnly => "how-refused-front-only",
        Refused::ReadsBackDifferently => "how-refused-reads-back",
    };
    get(id, &[("name", text(name)), ("home", text(home))])
}

/// A likely mistake in what was asked. `desktop`: this system has one.
pub fn check(check: &Check, name: &RawText, folder: Option<&RawText>, desktop: bool) -> String {
    let named = ("name", text(name));
    let folder = ("folder", text(folder.unwrap_or(&RawText::default())));
    match check {
        Check::Name(kind) => match kind {
            ProblemKind::TwinOfSystemName { meant, .. } => get(
                "how-did-you-mean",
                &[("meant", text(meant)), ("problem", problem(kind).into())],
            ),
            _ => problem(kind),
        },
        Check::ReplacesList => get("how-replaces-list", &[named]),
        Check::KeptAsText { written, instead } => get(
            "how-kept-as-text",
            &[
                ("written", written.clone().into()),
                ("instead", text(instead)),
            ],
        ),
        Check::MayBeSecret => get("how-may-be-secret", &[]),
        Check::SystemRelies => get("how-system-relies", &[named]),
        Check::NoSuchFolder(OnDisk::NotAFolder) => get("how-folder-not-a-folder", &[folder]),
        Check::NoSuchFolder(OnDisk::CouldNotLook(_)) => get("how-folder-not-looked", &[folder]),
        Check::NoSuchFolder(OnDisk::Missing | OnDisk::Folder) => {
            get("how-folder-missing", &[folder])
        }
        Check::AlreadyInList {
            at,
            sure,
            terminals_only,
        } => {
            let id = match (sure, *terminals_only && desktop) {
                (true, true) => "how-already-in-terminals",
                (true, false) => "how-already-in-list",
                (false, _) => "how-already-in-list-maybe",
            };
            get(id, &[named, ("line-of", line_of(at).into())])
        }
    }
}

/// The file's other lines that set the name, before the new one.
pub fn also_sets(lines: &[Location], name: &RawText) -> String {
    let named: Vec<String> = lines.iter().map(line_of).collect();
    get(
        "how-also-sets",
        &[
            ("lines", join_list(&named).into()),
            ("count", lines.len().into()),
            ("name", text(name)),
        ],
    )
}

/// Whom a line read later wins for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinsFor {
    Everything,
    /// Terminals, on a system with a desktop.
    Terminals,
    /// Shells started after the login, on one without.
    LaterShells,
}

/// A line read later that undoes what was asked.
pub fn again(line: &Again, name: &RawText, wins_for: WinsFor) -> String {
    let sure = ("sure", if line.sure { "yes" } else { "no" }.into());
    let name = ("name", text(name));
    let does = match &line.does {
        Does::Sets => get("how-again-sets", &[sure, name]),
        Does::Unsets => get("how-again-unsets", &[sure, name]),
        Does::SetsThrough(command) => get(
            "how-again-through",
            &[sure, name, ("command", command.clone().into())],
        ),
    };
    let mut at = line_of(&line.at);
    // The outermost reading line is the one to look for in the user's own file.
    if let Some(via) = line.via.first() {
        at = get(
            "how-line-via",
            &[("line-of", at.into()), ("via", line_of(via).into())],
        );
    }
    let id = match wins_for {
        WinsFor::Everything => "how-later",
        WinsFor::Terminals => "how-later-in-terminals",
        WinsFor::LaterShells => "how-later-in-shells",
    };
    get(
        id,
        &[
            ("line-of", at.into()),
            ("does", does.into()),
            ("file", text(&line.at.file)),
        ],
    )
}

/// bash reads `instead` in place of `file` (`~/.profile`).
pub fn login_shell_reads(instead: &RawText, file: &RawText) -> String {
    get(
        "how-login-shell",
        &[("instead", text(instead)), ("file", text(file))],
    )
}

/// One of the desktop's scripts mentions the name.
pub fn desktop_mentions(script: &RawText, name: &RawText, profile: &RawText) -> String {
    get(
        "how-desktop-mentions",
        &[
            ("file", text(script)),
            ("name", text(name)),
            ("profile", text(profile)),
        ],
    )
}

/// Nothing read later undoes it.
pub fn wins(asked: Asked, name: &RawText) -> String {
    get(
        "how-wins",
        &[("asked", asked_id(asked)), ("name", text(name))],
    )
}

/// Whom the change reaches. `bash_own`: a setting of bash itself. `both`: terminals and the
/// desktop alike.
pub fn scope(asked: Asked, bash_own: bool, both: bool) -> String {
    if bash_own {
        get("how-scope-bash", &[])
    } else {
        let whereabouts = if both { "both" } else { "other" };
        get(
            "how-scope",
            &[("asked", asked_id(asked)), ("where", whereabouts.into())],
        )
    }
}

/// An `eval` line whose output the app can't see.
pub fn eval_not_checked(at: &Location, name: &RawText) -> String {
    get(
        "how-not-checked-eval",
        &[("line-of", line_of(at).into()), ("name", text(name))],
    )
}

/// A file read later that the app didn't read.
pub fn not_checked(file: &NotChecked) -> String {
    get(
        "how-not-checked",
        &[("file", file_not_checked(file).into())],
    )
}

/// The files bash's Tab completion loads, all in one.
pub fn completion_not_checked(name: &RawText) -> String {
    get("how-not-checked-completion", &[("name", text(name))])
}

/// A file the desktop reads later that the app didn't look into.
pub fn desktop_not_checked(file: &RawText, profile: &RawText) -> String {
    get(
        "how-not-checked-desktop",
        &[("file", text(file)), ("profile", text(profile))],
    )
}

/// The heading over what is worth knowing.
pub fn worth_knowing(count: usize) -> String {
    get("how-worth-knowing", &[("count", count.into())])
}

#[cfg(test)]
mod tests {
    use super::*;
    use enviromentat_core::lists::OnDisk;
    use enviromentat_core::model::{OsError, OsErrorKind};

    fn raw(text: &str) -> RawText {
        RawText::from(text)
    }

    fn at(file: &str, line: u32) -> Location {
        Location {
            file: raw(file),
            line: Some(line),
        }
    }

    /// Every message is there and filled in: a missing one shows as its ID, a variable not
    /// given as `{$name}`.
    fn whole(words: &str) {
        assert!(!words.starts_with("how-"), "{words}");
        assert!(!words.contains("{$"), "{words}");
    }

    #[test]
    fn every_refusal_and_instruction_has_its_words() {
        for why in [
            Refused::NotAName,
            Refused::ReadOnly,
            Refused::ControlCharacter,
            Refused::NotAList,
            Refused::NotAFullPath,
            Refused::HoldsSeparator,
            Refused::FrontOnly,
            Refused::ReadsBackDifferently,
        ] {
            whole(&refused(why, &raw("X"), &raw("/home/u")));
        }
        let at = at("~/.profile", 3);
        for place in [Place::EnvironmentD { at: at.clone() }, Place::NotSet] {
            whole(&no_steps(&place, &raw("X")));
        }
        for todo in [
            Do::OpenFile(raw("/home/u/.profile")),
            Do::CreateFile(raw("/home/u/.profile")),
            Do::AddLine,
            Do::AddLineAbove(at.clone()),
            Do::OnlyLine,
            Do::ChangeLine(at.clone()),
            Do::DeleteLine(at.clone()),
            Do::CreateFolder(at),
            Do::LogOutAndIn,
            Do::OpenNewTerminal,
            Do::Check,
        ] {
            for desktop in [false, true] {
                whole(&step(&todo, &raw("X"), Some(&raw("/x")), desktop));
            }
        }
        for asked in [Asked::Set, Asked::Unset, Asked::Add] {
            for bash_own in [false, true] {
                whole(&title(asked, &raw("X"), Some(&raw("/x")), bash_own));
            }
        }
        for id in [
            "how-may-be-secret-history",
            "how-step-open-hidden",
            "how-good-to-know",
        ] {
            whole(&get(id, &[]));
        }
        whole(&worth_knowing(2));
    }

    #[test]
    fn every_check_has_its_words() {
        let error = OsError {
            kind: OsErrorKind::PermissionDenied,
            message: String::new(),
        };
        let already = |sure, terminals_only| Check::AlreadyInList {
            at: at("~/.bashrc", 2),
            sure,
            terminals_only,
        };
        for said in [
            Check::ReplacesList,
            Check::KeptAsText {
                written: "~".into(),
                instead: raw("/home/u"),
            },
            Check::MayBeSecret,
            Check::SystemRelies,
            Check::NoSuchFolder(OnDisk::Missing),
            Check::NoSuchFolder(OnDisk::NotAFolder),
            Check::NoSuchFolder(OnDisk::CouldNotLook(error)),
            already(true, true),
            already(true, false),
            already(false, true),
        ] {
            whole(&check(&said, &raw("PATH"), Some(&raw("/x")), true));
        }
        let relies = |name| check(&Check::SystemRelies, &raw(name), None, true);
        assert!(relies("PATH").contains("commands will no longer be found"));
        assert!(relies("HOME").contains("rely on `HOME`"));
    }

    #[test]
    fn a_later_line_says_where_it_is_and_what_it_does() {
        let mut line = Again {
            at: at("~/.config/env", 3),
            via: vec![at("~/.profile", 40)],
            does: Does::Sets,
            sure: true,
        };
        assert_eq!(
            again(&line, &raw("EDITOR"), WinsFor::Everything),
            "`~/.config/env` line 3 (read by `~/.profile` line 40) sets `EDITOR` later, \
             which would undo this. Change that line instead."
        );
        line.via.clear();
        line.sure = false;
        line.does = Does::SetsThrough("dircolors".into());
        assert_eq!(
            again(&line, &raw("LS_COLORS"), WinsFor::Terminals),
            "`~/.config/env` line 3 may set `LS_COLORS` (by running `dircolors`), for \
             terminals only: terminals will go by that line instead."
        );
        line.does = Does::Unsets;
        whole(&again(&line, &raw("X"), WinsFor::LaterShells));
    }

    #[test]
    fn lines_before_the_new_one_are_counted() {
        let two = [at("~/.profile", 4), at("~/.profile", 9)];
        assert_eq!(
            also_sets(&two, &raw("X")),
            "`~/.profile` line 4 and `~/.profile` line 9 also set `X`. The new line goes \
             after, so it has the last word."
        );
        assert!(also_sets(&two[..1], &raw("X")).contains("also sets `X`"));
    }

    #[test]
    fn scope_and_winning_differ_by_action() {
        for asked in [Asked::Set, Asked::Unset, Asked::Add] {
            let both = scope(asked, false, true);
            whole(&both);
            assert!(
                both.ends_with("programs, in terminals and on the desktop."),
                "{both}"
            );
            assert!(scope(asked, false, false).ends_with("programs."));
            whole(&wins(asked, &raw("X")));
        }
        whole(&scope(Asked::Set, true, false));
        whole(&completion_not_checked(&raw("X")));
        whole(&login_shell_reads(
            &raw("~/.bash_login"),
            &raw("~/.profile"),
        ));
        whole(&desktop_mentions(&raw("/x"), &raw("X"), &raw("~/.profile")));
        whole(&desktop_not_checked(&raw("/x"), &raw("~/.profile")));
        whole(&eval_not_checked(&at("/x", 1), &raw("X")));
    }
}
