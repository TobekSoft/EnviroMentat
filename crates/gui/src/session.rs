//! What the window asks for, answered without Tauri, so it can be tested as plain Rust.
//! The commands in `main.rs` only pass requests here.

use std::ffi::OsStr;

use enviromentat_collect_local::startup::Places;
use enviromentat_core::RawText;
use enviromentat_core::model::{Context, Host, Source, UserMode};
use enviromentat_view::Reveal;
use enviromentat_view::files::{self, FilesView};
use enviromentat_view::flat::{self, FlatView, Request};
use enviromentat_view::not_supported::NotSupportedView;
use serde::{Deserialize, Serialize};

/// The page's request for the flat view (spec §4, guard 3: a named action, not a callback).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Asked {
    /// The server to show, by its name in the list; `None` for this computer.
    #[serde(default)]
    pub server: Option<String>,
    /// The user agreed to connect to a server never connected to before.
    #[serde(default)]
    pub accept_new: bool,
    /// The names whose values to show although they may be secret.
    pub reveal: Vec<RawText>,
    /// The search, if any.
    pub filter: Option<String>,
    /// Read again and mark what changed since the last capture.
    pub refresh: bool,
}

/// The page's request for the startup-files view (By place, spec §10).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AskedFiles {
    /// The server to show, by its name in the list; `None` for this computer.
    #[serde(default)]
    pub server: Option<String>,
    /// The names whose values to show although they may be secret.
    pub reveal: Vec<RawText>,
    /// The search, if any.
    pub filter: Option<String>,
}

/// The startup-files view, as asked. It keeps nothing between requests: what changed since
/// the last capture is the flat view's to say.
pub fn files(places: &Places, asked: AskedFiles) -> FilesView {
    files::startup_files(places, &Reveal::Names(asked.reveal))
        .search(asked.filter.filter(|text| !text.is_empty()))
}

/// What the window shows: the flat view, or, when no platform manifest fits this system,
/// why not (spec §12). Each says which it is in its JSON's `view`, so neither needs a tag.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Shown {
    // Boxed: a flat view is large, and the enum would otherwise be as large for both.
    Flat(Box<FlatView>),
    NotSupported(NotSupportedView),
    Trouble(TroubleView),
}

/// In place of a server's settings when they can't be shown (spec §7.4).
#[derive(Debug, Serialize)]
pub struct TroubleView {
    /// Always "trouble".
    pub view: &'static str,
    /// Why, in paragraphs.
    pub words: Vec<String>,
    /// What `ssh` or the server said, as it came: shown as text.
    pub said: Option<String>,
    /// Asking again needs the user's word for it: a server never connected to before.
    pub agree: bool,
}

/// What the page is given: the view, and what to say above it when it's a server's.
#[derive(Debug, Serialize)]
pub struct Answered {
    pub shown: Shown,
    pub band: Vec<String>,
}

/// The window's memory between requests: the last capture, for Refresh to compare with.
#[derive(Default)]
pub struct Session {
    last: Option<FlatView>,
    /// The capture before that: what the last refresh compared with, so that a search or a
    /// reveal after it still shows what changed.
    before: Option<FlatView>,
}

impl Session {
    /// The flat view of what the startup files set, as asked. Only a refresh (or the first
    /// request) moves the last capture on: a search or a reveal shows the same capture again.
    pub fn view(
        &mut self,
        places: &Places,
        session_type: Option<&OsStr>,
        asked: Asked,
    ) -> Result<FlatView, String> {
        let request = Request {
            context: Context {
                host: Host::Local,
                user: UserMode::Current,
                source: Source::Terminal,
            },
            reveal: Reveal::Names(asked.reveal),
            // An empty search box means no search, not "matches everything, marked".
            filter: asked.filter.filter(|text| !text.is_empty()),
        };
        let current = flat::flat(places, session_type, &request)
            .map_err(|_| "this context isn't supported yet".to_string())?;
        if asked.refresh {
            self.before = self.last.take();
        }
        let shown = match &self.before {
            Some(before) => flat::refresh(before, current.clone())
                .map_err(|_| "the last capture is of another context".to_string())?,
            None => current.clone(),
        };
        if self.last.is_none() {
            self.last = Some(current);
        }
        Ok(shown)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use enviromentat_view::Value;
    use enviromentat_view::flat::Change;
    use std::path::{Path, PathBuf};

    /// A copy of the golden fixture tree (made up, spec §13), so a test can change it.
    pub(crate) struct Tree(pub(crate) PathBuf);

    impl Tree {
        fn new(name: &str) -> Self {
            Self::of("golden", name)
        }

        /// A copy of another fixture tree.
        pub(crate) fn of(fixture: &str, name: &str) -> Self {
            let from = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures")
                .join(fixture)
                .join("tree");
            let to = std::env::temp_dir()
                .join(format!("enviromentat-gui-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&to);
            copy(&from, &to);
            Tree(to)
        }

        pub(crate) fn places(&self) -> Places {
            Places::fake(self.0.clone(), PathBuf::from("/home/u")).expect("detected")
        }

        /// Adds to a file, new or not.
        pub(crate) fn append(&self, file: &str, line: &str) {
            let path = self.0.join(file.trim_start_matches('/'));
            let mut text = std::fs::read_to_string(&path).unwrap_or_default();
            text.push_str(line);
            std::fs::write(path, text).unwrap();
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_symlink() {
                std::os::unix::fs::symlink(std::fs::read_link(entry.path()).unwrap(), target)
                    .unwrap();
            } else if entry.file_type().unwrap().is_dir() {
                copy(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    fn value_of(view: &FlatView, name: &str) -> Value {
        let row = view.rows.iter().find(|row| row.name == RawText::from(name));
        row.unwrap().setting.value.clone()
    }

    #[test]
    fn secrets_stay_hidden_until_revealed_by_name() {
        let tree = Tree::new("reveal");
        let mut session = Session::default();
        let view = session
            .view(&tree.places(), None, Asked::default())
            .unwrap();
        assert_eq!(value_of(&view, "GH_TOKEN"), Value::Masked);
        let asked = Asked {
            reveal: vec![RawText::from("GH_TOKEN")],
            ..Asked::default()
        };
        let view = session.view(&tree.places(), None, asked).unwrap();
        assert!(matches!(value_of(&view, "GH_TOKEN"), Value::Set { .. }));
    }

    #[test]
    fn refresh_marks_changes_since_the_last_refresh_not_the_last_search() {
        let tree = Tree::new("refresh");
        let mut session = Session::default();
        session
            .view(&tree.places(), None, Asked::default())
            .unwrap();
        tree.append("/home/u/.bash_login", "export PAGER=less\n");
        // A search re-reads, but doesn't become the last capture...
        let search = Asked {
            filter: Some("pager".to_string()),
            ..Asked::default()
        };
        let searched = session.view(&tree.places(), None, search).unwrap();
        assert!(searched.rows.iter().all(|row| row.change.is_none()));
        // ...so Refresh still marks PAGER as new since the first capture.
        let refresh = Asked {
            refresh: true,
            ..Asked::default()
        };
        let view = session.view(&tree.places(), None, refresh.clone()).unwrap();
        let pager = view
            .rows
            .iter()
            .find(|row| row.name == RawText::from("PAGER"));
        assert_eq!(pager.unwrap().change.as_ref().unwrap().fact, Change::New);
        // A second refresh with nothing changed: everything the same.
        let again = session.view(&tree.places(), None, refresh).unwrap();
        assert!(again.rows.iter().all(|row| {
            row.change
                .as_ref()
                .is_some_and(|c| matches!(c.fact, Change::Same | Change::NotCompared))
        }));
    }

    #[test]
    fn what_refresh_marked_stays_for_the_next_search() {
        let tree = Tree::new("refresh-search");
        let mut session = Session::default();
        let refresh = Asked {
            refresh: true,
            ..Asked::default()
        };
        session
            .view(&tree.places(), None, Asked::default())
            .unwrap();
        tree.append("/home/u/.bash_login", "export PAGER=less\n");
        session.view(&tree.places(), None, refresh).unwrap();
        let search = Asked {
            filter: Some("pager".to_string()),
            ..Asked::default()
        };
        let view = session.view(&tree.places(), None, search).unwrap();
        let mut rows = view.rows.iter();
        let pager = rows.find(|row| row.name == RawText::from("PAGER")).unwrap();
        assert!(pager.matches);
        assert_eq!(pager.change.as_ref().unwrap().fact, Change::New);
    }

    #[test]
    fn by_place_searches_and_reveals_by_name() {
        let tree = Tree::new("files");
        // The one line that sets GH_TOKEN: its value, and whether it matches.
        let token = |asked: AskedFiles| {
            let view = files(&tree.places(), asked);
            let mut lines = view.groups[0].files.iter().flat_map(|file| &file.lines);
            let line = lines.find(|line| line.name == RawText::from("GH_TOKEN"));
            line.map(|line| (line.setting.value.clone(), line.matches))
                .unwrap()
        };
        assert_eq!(token(AskedFiles::default()), (Value::Masked, true));
        let (value, matches) = token(AskedFiles {
            reveal: vec![RawText::from("GH_TOKEN")],
            filter: Some("editor".to_string()),
            ..AskedFiles::default()
        });
        assert!(matches!(value, Value::Set { .. }));
        assert!(!matches);
        // An empty search box is no search.
        let (_, matches) = token(AskedFiles {
            filter: Some(String::new()),
            ..AskedFiles::default()
        });
        assert!(matches);
    }

    #[test]
    fn an_empty_search_is_no_search() {
        let tree = Tree::new("empty-search");
        let asked = Asked {
            filter: Some(String::new()),
            ..Asked::default()
        };
        let view = Session::default()
            .view(&tree.places(), None, asked)
            .unwrap();
        assert_eq!(view.filter, None);
        assert!(view.rows.iter().all(|row| row.matches));
    }
}
