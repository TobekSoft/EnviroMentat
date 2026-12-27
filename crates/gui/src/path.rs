//! The folders added to `PATH` in the window (spec §10), as the page asks for them: what
//! the `path-folders` crate finds, in words. That crate does the writing.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;

use enviromentat_collect_local::startup::Places;
use enviromentat_core::RawText;
use enviromentat_core::how_to::Action;
use enviromentat_core::path_folders::{Edit, FILE, LOAD, typed};
use enviromentat_path_folders::{self as path_folders, Plan};
use enviromentat_view::Reveal;
use enviromentat_view::how_to::{Step, how_to};
use enviromentat_words::path_folders as say;
use enviromentat_words::with_tilde;
use serde::{Deserialize, Serialize};

/// A change the page asks for. A folder in the list comes back as the view gave it; a new
/// one as the user typed it.
#[derive(Debug, Clone, Deserialize)]
pub enum AskedEdit {
    Add { folder: String },
    Change { from: RawText, to: String },
    Remove { folder: RawText },
    Move { folder: RawText, earlier: bool },
}

#[derive(Debug, Clone, Deserialize)]
pub struct AskedPath {
    pub edit: AskedEdit,
    /// The user has seen what [`Answer::Confirm`] says.
    pub confirmed: bool,
}

/// The folders as they are.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct PathState {
    /// Why those added here can't be changed; `None` when they can.
    pub why_not: Option<String>,
    /// Those that programs don't have yet: they do after the next login.
    pub waiting: Vec<RawText>,
}

/// What became of a change.
#[derive(Debug, Serialize)]
#[serde(tag = "answer")]
pub enum Answer {
    Done {
        /// The command that gives an open terminal the folders at once. `None` after a
        /// removal or a move: it only adds.
        use_now: Option<String>,
    },
    /// Nothing is written until the user agrees.
    Confirm {
        /// What to look at first.
        warnings: Vec<String>,
        /// The first time: what is done to `~/.profile`.
        first: Option<FirstTime>,
    },
    Refused {
        words: String,
        /// How to do it by hand, when the setup is one the app doesn't write to.
        steps: Vec<Step>,
    },
}

/// Each sentence, and what it is about, set apart.
#[derive(Debug, Serialize)]
pub struct FirstTime {
    pub adds: String,
    pub line: String,
    pub keeps: String,
    pub undo: String,
    pub undo_command: String,
}

/// `in_use`: the `PATH` this window was started with, the session's own.
pub fn state(places: &Places, in_use: &OsStr) -> PathState {
    match path_folders::current(places) {
        Ok(current) => {
            let has = |folder: &RawText| {
                let mut entries = in_use.as_bytes().split(|&b| b == b':');
                entries.any(|entry| entry == folder.as_bytes())
            };
            PathState {
                why_not: None,
                waiting: current.folders.into_iter().filter(|f| !has(f)).collect(),
            }
        }
        Err(why) => PathState {
            why_not: Some(tilde(places, say::why_not(&why, None, &home(places)))),
            waiting: Vec::new(),
        },
    }
}

pub fn change(places: &Places, asked: &AskedPath) -> Answer {
    let home = home(places);
    let edit = match asked.edit.clone() {
        AskedEdit::Add { folder } => Edit::Add(typed(&folder, &home)),
        AskedEdit::Change { from, to } => Edit::Change {
            from,
            to: typed(&to, &home),
        },
        AskedEdit::Remove { folder } => Edit::Remove(folder),
        AskedEdit::Move { folder, earlier } => Edit::Move { folder, earlier },
    };
    let done = path_folders::plan(places, &edit).and_then(|plan| {
        if !asked.confirmed
            && let Some(question) = question(places, &edit, &plan)
        {
            return Ok(question);
        }
        let use_now = edit.new_folder().map(|_| format!(". ~/{FILE}"));
        path_folders::apply(places, &edit).map(|()| Answer::Done { use_now })
    });
    done.unwrap_or_else(|why| {
        let folder = edit.new_folder();
        let steps = match folder {
            Some(folder) if why.by_hand() => how_to(places, &add(folder), &Reveal::None).steps,
            _ => Vec::new(),
        };
        Answer::Refused {
            words: tilde(places, say::why_not(&why, folder, &home)),
            steps,
        }
    })
}

/// What the user should see before `edit` is made; `None` when it needs no asking.
fn question(places: &Places, edit: &Edit, plan: &Plan) -> Option<Answer> {
    let mut warnings = Vec::new();
    if let Some(folder) = edit.new_folder() {
        if plan.others_can_write {
            warnings.push(tilde(places, say::others_can_write(folder)));
        }
        // What would undo it, or has the folder already in part, as `how-to` says it.
        let advice = how_to(places, &add(folder), &Reveal::None);
        warnings.extend(advice.check_first.into_iter().map(|point| point.words));
    }
    let first = plan.first.as_ref().map(|first| {
        if !first.also.is_empty() {
            warnings.push(tilde(places, say::also(&first.also)));
        }
        let [copy, profile] =
            [&first.copy, &first.profile].map(|file| tilde(places, file.to_string_lossy().into()));
        FirstTime {
            adds: say::first(),
            line: LOAD.to_string(),
            keeps: tilde(places, say::first_copy(&first.copy)),
            undo: say::first_undo(),
            undo_command: format!("cp {copy} {profile}"),
        }
    });
    (first.is_some() || !warnings.is_empty()).then_some(Answer::Confirm { warnings, first })
}

fn add(folder: &RawText) -> Action {
    Action::Add {
        name: "PATH".into(),
        folder: folder.clone(),
        at_end: false,
    }
}

fn home(places: &Places) -> RawText {
    RawText::from(places.home.as_os_str().as_bytes())
}

fn tilde(places: &Places, words: String) -> String {
    with_tilde(&words, &places.home.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::Tree;
    use enviromentat_view::flat::FlatView;

    fn mint(name: &str) -> Tree {
        let tree = Tree::of("linuxmint", name);
        for folder in ["home/u/tools/bin", "opt/x"] {
            std::fs::create_dir_all(tree.0.join(folder)).unwrap();
        }
        tree
    }

    fn ask(tree: &Tree, edit: AskedEdit, confirmed: bool) -> Answer {
        change(&tree.places(), &AskedPath { edit, confirmed })
    }

    fn add(folder: &str) -> AskedEdit {
        AskedEdit::Add {
            folder: folder.to_string(),
        }
    }

    fn path_entries(tree: &Tree) -> Vec<(String, bool)> {
        let view: FlatView = crate::session::Session::default()
            .view(&tree.places(), None, Default::default())
            .unwrap();
        let row = view.rows.iter().find(|row| row.name == "PATH".into());
        let row = row.unwrap();
        // The app doesn't doubt its own line.
        assert_eq!(row.only_if, None);
        let entries = row.entries.as_ref().unwrap().iter();
        entries.map(|e| (e.shown.clone(), e.added_here)).collect()
    }

    #[test]
    fn the_first_folder_asks_and_the_next_doesnt() {
        let tree = mint("path-first");
        let Answer::Confirm { warnings, first } = ask(&tree, add("~/tools/bin"), false) else {
            panic!("asks first");
        };
        assert_eq!(warnings, [""; 0]);
        let first = first.unwrap();
        assert_eq!(first.line, LOAD);
        assert_eq!(
            first.undo_command,
            "cp ~/.profile.before-enviromentat ~/.profile"
        );
        assert!(!path_entries(&tree).iter().any(|(_, here)| *here));

        for (folder, confirmed) in [("~/tools/bin", true), ("/opt/x", false)] {
            let Answer::Done { use_now } = ask(&tree, add(folder), confirmed) else {
                panic!("done");
            };
            assert_eq!(use_now.unwrap(), ". ~/.config/enviromentat/path.sh");
        }
        // The two added here, then the login's own from `/etc/environment`.
        let entries = path_entries(&tree);
        assert_eq!(
            entries[..3],
            [
                ("/opt/x".to_string(), true),
                ("/home/u/tools/bin".to_string(), true),
                ("/usr/local/sbin".to_string(), false),
            ]
        );
        assert!(!entries[3..].iter().any(|(_, here)| *here));
        let in_use = OsStr::new("/usr/bin:/opt/x");
        assert_eq!(
            state(&tree.places(), in_use),
            PathState {
                why_not: None,
                waiting: vec!["/home/u/tools/bin".into()],
            }
        );
    }

    #[test]
    fn after_a_removal_there_is_no_command_for_open_terminals() {
        let tree = mint("path-use-now");
        ask(&tree, add("/opt/x"), true);
        let remove = AskedEdit::Remove {
            folder: "/opt/x".into(),
        };
        assert!(matches!(
            ask(&tree, remove, false),
            Answer::Done { use_now: None }
        ));
    }

    #[test]
    fn a_setup_the_app_leaves_alone_gets_the_steps() {
        let tree = mint("path-by-hand");
        tree.append("/home/u/.bash_profile", "export A=1\n");
        let Answer::Refused { words, steps } = ask(&tree, add("/opt/x"), true) else {
            panic!("refused");
        };
        assert!(words.contains("`~/.bash_profile`"), "{words}");
        assert!(steps.iter().any(|step| step.copy.is_some()));
        // A folder that isn't there is the user's to put right: no steps.
        let Answer::Refused { words, steps } = ask(&tree, add("~/none"), true) else {
            panic!("refused");
        };
        assert!(words.contains("`~/none`") && steps.is_empty(), "{words}");
    }

    #[test]
    fn a_login_file_that_comes_later_is_noticed() {
        let tree = mint("path-later");
        ask(&tree, add("/opt/x"), true);
        tree.append("/home/u/.bash_profile", "export A=1\n");
        let Answer::Refused { words, .. } = ask(&tree, add("~/tools/bin"), true) else {
            panic!("refused");
        };
        assert!(words.contains("`~/.bash_profile`"), "{words}");
        let state = state(&tree.places(), OsStr::new(""));
        assert!(state.why_not.unwrap().contains("`~/.bash_profile`"));
    }

    #[test]
    fn a_removal_never_asks_about_profile() {
        let tree = mint("path-own-line");
        ask(&tree, add("/opt/x"), true);
        // The line in ~/.profile, written another way.
        let profile = tree.0.join("home/u/.profile");
        let text = std::fs::read_to_string(&profile).unwrap();
        let mine = text.replace(LOAD, ". ~/.config/enviromentat/path.sh");
        std::fs::write(&profile, &mine).unwrap();
        let remove = AskedEdit::Remove {
            folder: "/opt/x".into(),
        };
        assert!(matches!(ask(&tree, remove, false), Answer::Done { .. }));
        assert!(!path_entries(&tree).iter().any(|(_, here)| *here));
        assert_eq!(std::fs::read_to_string(&profile).unwrap(), mine);
    }

    #[test]
    fn a_list_edited_by_hand_cant_be_changed() {
        let tree = mint("path-edited");
        ask(&tree, add("/opt/x"), true);
        tree.append("/home/u/.config/enviromentat/path.sh", "# mine\n");
        let state = state(&tree.places(), OsStr::new(""));
        assert!(state.why_not.unwrap().contains("edited by hand"));
    }
}
