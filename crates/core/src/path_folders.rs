//! The folders the window adds to the user's own `PATH` (spec §10, Your `PATH` folders):
//! the text of the file they are kept in, and what can be done with them. Pure: the
//! `path-folders` crate does the writing.

use serde::{Deserialize, Serialize};

use crate::RawText;
use crate::how_to::{Action, Refused, shell_line};
use crate::model::Location;
use crate::startup::{Statement, shell};

/// The file the folders are kept in, under the home folder. Fixed, whatever
/// `XDG_CONFIG_HOME` says: `~/.profile` has to find it before anything has set that name.
pub const FILE: &str = ".config/enviromentat/path.sh";

/// The line in `~/.profile` that reads [`FILE`]. With the file gone it does nothing: a
/// bare `. file` would stop `sh`, and the login with it.
pub const LOAD: &str = r#"if [ -r "$HOME/.config/enviromentat/path.sh" ]; then . "$HOME/.config/enviromentat/path.sh"; fi"#;

/// What [`LOAD`] comes to when the file is there, which the collector finds out by reading
/// it: so the app doesn't doubt its own line.
pub(crate) const LOAD_SETTLED: &str = r#". "$HOME/.config/enviromentat/path.sh""#;

const HEADER: &str = "\
# Folders added to PATH in EnviroMentat's window. Change them there: once this file is
# edited by hand, the app leaves it alone. The last line is searched first.
";

/// Whether `path` is the file the folders are kept in, for the account at `home`.
pub fn is_file(path: &RawText, home: &[u8]) -> bool {
    path.as_bytes()
        .strip_prefix(home)
        .and_then(|rest| rest.strip_prefix(b"/"))
        == Some(FILE.as_bytes())
}

/// The file's text for `folders`, which are in the order they are searched.
pub fn write(folders: &[RawText], home: &RawText) -> Result<Vec<u8>, Refused> {
    let mut text = HEADER.as_bytes().to_vec();
    // Each line goes in front of what is there, so the first to be searched comes last.
    for folder in folders.iter().rev() {
        let add = Action::Add {
            name: "PATH".into(),
            folder: folder.clone(),
            at_end: false,
        };
        text.extend_from_slice(shell_line(&add, home)?.as_bytes());
        text.push(b'\n');
    }
    Ok(text)
}

/// The folders in the file, in the order they are searched. `None` when it holds anything
/// the app wouldn't have written: someone edited it.
pub fn read(text: &[u8], home: &RawText) -> Option<Vec<RawText>> {
    let mut folders = Vec::new();
    for statement in shell::parse(text).statements {
        let Statement::Assign { value, .. } = statement else {
            return None;
        };
        let value = value.expand(&|name| match name {
            b"HOME" => Some(home.as_bytes().to_vec()),
            b"PATH" => Some(Vec::new()),
            _ => None,
        });
        folders.push(RawText::from(value.value.strip_suffix(b":")?));
    }
    folders.reverse();
    // Written again it has to come out the same, to the byte.
    (write(&folders, home).ok()? == text).then_some(folders)
}

/// A folder as the user typed or pasted it, as a full path: spaces around it dropped, `~`
/// and `$HOME` at its start filled in, no `/` at its end.
pub fn typed(text: &str, home: &RawText) -> RawText {
    let text = text.trim();
    let rest = ["~", "$HOME"]
        .iter()
        .filter_map(|start| text.strip_prefix(start))
        .find(|rest| rest.is_empty() || rest.starts_with('/'));
    let mut path = match rest {
        Some(rest) => [home.as_bytes(), rest.as_bytes()].concat(),
        None => text.as_bytes().to_vec(),
    };
    while path.len() > 1 && path.ends_with(b"/") {
        path.pop();
    }
    RawText::from(path)
}

/// One change to the folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// At the front, where it is searched first.
    Add(RawText),
    Change {
        from: RawText,
        to: RawText,
    },
    Remove(RawText),
    /// One place earlier in the search, or later.
    Move {
        folder: RawText,
        earlier: bool,
    },
}

impl Edit {
    /// The folder that is new to the list, if any.
    pub fn new_folder(&self) -> Option<&RawText> {
        match self {
            Edit::Add(folder) | Edit::Change { to: folder, .. } => Some(folder),
            Edit::Remove(_) | Edit::Move { .. } => None,
        }
    }

    /// `folders` with the change made. `None` when the folder it is about isn't among them.
    pub fn apply(&self, folders: &[RawText]) -> Option<Vec<RawText>> {
        let mut folders = folders.to_vec();
        let find = |wanted: &RawText| folders.iter().position(|folder| folder == wanted);
        match self {
            Edit::Add(folder) => folders.insert(0, folder.clone()),
            Edit::Change { from, to } => {
                let at = find(from)?;
                folders[at] = to.clone();
            }
            Edit::Remove(folder) => {
                let at = find(folder)?;
                folders.remove(at);
            }
            Edit::Move { folder, earlier } => {
                let at = find(folder)?;
                let to = if *earlier { at.checked_sub(1)? } else { at + 1 };
                if to >= folders.len() {
                    return None;
                }
                folders.swap(at, to);
            }
        }
        Some(folders)
    }
}

/// Why a change isn't made. Nothing has been written then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhyNot {
    /// `PATH` can't hold this folder, or it isn't a full path.
    Folder(Refused),
    NoSuchFolder,
    NotAFolder,
    CouldNotLook,
    /// One of the folders added here already.
    AddedAlready,
    /// The line there adds it.
    InPathAlready(Location),
    /// The line there adds it as soon as the folder exists.
    ComesByItself(Location),
    /// The folder to change isn't in the list any more.
    Gone,
    /// The window runs as root.
    AsRoot,
    NoProfile,
    /// `~/.profile`, or the app's own file, is a link.
    IsALink(RawText),
    /// It can't be written, or belongs to another account.
    NotWritable(RawText),
    /// `sh -n` finds a mistake in `~/.profile` as it is.
    ProfileHasMistake,
    /// bash reads this file in place of `~/.profile`.
    ReadsInstead(RawText),
    /// `~/.profile` may stop before its last line.
    ProfileMayStop,
    /// The app's own file holds something the app didn't write.
    EditedByHand,
    /// A file changed between being read and being written.
    ChangedMeanwhile,
    /// The system refused.
    Failed(String),
}

impl WhyNot {
    /// Whether doing it by hand is the way: the setup is one the app doesn't write to.
    pub fn by_hand(&self) -> bool {
        matches!(
            self,
            WhyNot::NoProfile
                | WhyNot::IsALink(_)
                | WhyNot::NotWritable(_)
                | WhyNot::ReadsInstead(_)
                | WhyNot::ProfileMayStop
                | WhyNot::EditedByHand
        )
    }
}

/// `~/.profile` with the line that reads the app's file at its end, or `None` when that
/// line isn't sure to run: something before it may end the file, or swallow the line.
pub fn with_load_line(profile: &[u8]) -> Option<Vec<u8>> {
    let mut text = profile.to_vec();
    if !text.is_empty() && !text.ends_with(b"\n") {
        text.push(b'\n');
    }
    text.extend_from_slice(LOAD.as_bytes());
    text.push(b'\n');
    let last = text.iter().filter(|&&b| b == b'\n').count();
    let statements = shell::parse(&text).statements;
    let stops = statements.iter().any(|statement| {
        matches!(
            statement,
            Statement::Return { .. } | Statement::InteractiveCheck { .. }
        )
    });
    let runs = matches!(
        statements.last(),
        Some(Statement::Source { line, may_not_run: None, .. }) if *line as usize == last
    );
    (runs && !stops && !may_exit(profile)).then_some(text)
}

/// Whether `text` holds a command that ends the shell. By its words, so it can be wrong
/// about one inside quotes: then the user adds the line by hand, which is the safe way to
/// be wrong.
fn may_exit(text: &[u8]) -> bool {
    text.split(|&b| b == b'\n').any(|line| {
        let mut words = line
            .split(|&b| !(b.is_ascii_alphanumeric() || b"_#$-./".contains(&b)))
            .filter(|word| !word.is_empty())
            .take_while(|word| !word.starts_with(b"#"));
        words.any(|word| matches!(word, b"exit" | b"exec" | b"logout"))
    })
}

/// Whether `~/.profile` has the line that reads the app's file.
pub fn has_load_line(profile: &[u8]) -> bool {
    profile
        .split(|&b| b == b'\n')
        .any(|line| line.trim_ascii() == LOAD.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> RawText {
        "/home/u".into()
    }

    fn list(folders: &[&str]) -> Vec<RawText> {
        folders.iter().map(|&folder| folder.into()).collect()
    }

    #[test]
    fn what_is_written_reads_back_in_the_order_it_is_searched() {
        for folders in [
            &[][..],
            &["/home/u/tools/bin"],
            &["/opt/b", "/home/u", "/x y/$HOME\"`\\", "/é"],
        ] {
            let text = write(&list(folders), &home()).unwrap();
            assert_eq!(read(&text, &home()), Some(list(folders)));
        }
        let text = String::from_utf8(write(&list(&["/first", "/second"]), &home()).unwrap());
        let text = text.unwrap();
        let lines: Vec<&str> = text.lines().skip(2).collect();
        assert_eq!(
            lines,
            [
                "export PATH=\"/second:$PATH\"",
                "export PATH=\"/first:$PATH\""
            ]
        );
    }

    #[test]
    fn a_file_edited_by_hand_isnt_the_apps() {
        let written = String::from_utf8(write(&list(&["/a"]), &home()).unwrap()).unwrap();
        for edited in [
            String::new(),
            format!("{written}\n"),
            format!("{written}# mine\n"),
            format!("{written}export EDITOR=vim\n"),
            written.replace("export ", ""),
            written.replace(":$PATH", ""),
            format!("{written}rm -r x\n"),
        ] {
            assert_eq!(read(edited.as_bytes(), &home()), None, "{edited}");
        }
    }

    #[test]
    fn a_typed_folder_becomes_a_full_path() {
        for (text, path) in [
            (" ~/tools/bin/ \n", "/home/u/tools/bin"),
            ("$HOME/x", "/home/u/x"),
            ("~", "/home/u"),
            ("/opt/x//", "/opt/x"),
            ("/", "/"),
            // Another account's home folder isn't guessed at: refused later, as no path.
            ("~sam/x", "~sam/x"),
            ("tools", "tools"),
        ] {
            assert_eq!(typed(text, &home()), path.into(), "{text}");
        }
    }

    #[test]
    fn edits_change_only_their_folder() {
        let folders = list(&["/a", "/b", "/c"]);
        let done = |edit: Edit| edit.apply(&folders);
        assert_eq!(
            done(Edit::Add("/n".into())),
            Some(list(&["/n", "/a", "/b", "/c"]))
        );
        let change = Edit::Change {
            from: "/b".into(),
            to: "/n".into(),
        };
        assert_eq!(done(change), Some(list(&["/a", "/n", "/c"])));
        assert_eq!(done(Edit::Remove("/a".into())), Some(list(&["/b", "/c"])));
        assert_eq!(done(Edit::Remove("/x".into())), None);
        let shift = |folder: &str, earlier| {
            done(Edit::Move {
                folder: folder.into(),
                earlier,
            })
        };
        assert_eq!(shift("/b", true), Some(list(&["/b", "/a", "/c"])));
        assert_eq!(shift("/b", false), Some(list(&["/a", "/c", "/b"])));
        assert_eq!(shift("/a", true), None);
        assert_eq!(shift("/c", false), None);
    }

    #[test]
    fn the_load_line_goes_last_and_only_where_it_is_sure_to_run() {
        let with = with_load_line(b"export A=1").unwrap();
        assert_eq!(with, format!("export A=1\n{LOAD}\n").into_bytes());
        assert!(has_load_line(&with) && !has_load_line(b"export A=1"));
        assert!(with_load_line(b"").is_some());
        // A word in a comment, or a longer one, ends nothing.
        assert!(with_load_line(b"# then exit\nexit_code=1\n").is_some());
        for stops in [
            "return\n",
            "[ -z \"$PS1\" ] && return\n",
            "case $- in *i*) ;; *) return;; esac\n",
            "if [ -d /x ]; then exit; fi\n",
            "exec fish\n",
            // The line would become part of this one, or of an open block.
            "A=1 \\",
            "A=1 \\\n",
            "if true; then\n",
        ] {
            assert_eq!(with_load_line(stops.as_bytes()), None, "{stops}");
        }
    }

    #[test]
    fn the_apps_own_line_is_not_doubted_but_a_block_around_it_is() {
        let doubt = |text: String| match shell::parse(text.as_bytes()).statements.pop() {
            Some(Statement::Source { may_not_run, .. }) => may_not_run,
            other => panic!("{other:?}"),
        };
        assert_eq!(doubt(format!("{LOAD}\n")), None);
        assert!(doubt(format!("while x; do\n{LOAD}\ndone\n")).is_some());
    }

    #[test]
    fn the_file_is_known_by_its_place() {
        assert!(is_file(
            &"/home/u/.config/enviromentat/path.sh".into(),
            b"/home/u"
        ));
        assert!(!is_file(
            &"/home/v/.config/enviromentat/path.sh".into(),
            b"/home/u"
        ));
        assert!(LOAD.contains(FILE) && LOAD_SETTLED.contains(FILE));
    }
}
