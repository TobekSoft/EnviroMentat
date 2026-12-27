//! How to change a setting (spec §10, `how-to`): what to write in a startup file. The app
//! only says it; the user writes it (spec §2.1).
//!
//! The line itself is here, where it goes in [`place`], and what is read after it, so
//! whether it wins, in [`after`]. [`checks`] looks for mistakes in what was asked.

pub mod after;
pub mod checks;
pub mod desktop;
mod evals;
pub mod place;

use serde::{Deserialize, Serialize};

use crate::RawText;
use crate::lists::{self, Empty, IfUnset, ListKind};
use crate::model::Location;
use crate::startup::word::is_name;
use crate::startup::{Parsed, Statement, shell};

/// What the user wants done to a setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// `NAME=value`, for the environment.
    Set { name: RawText, value: RawText },
    /// Removes the setting.
    Unset { name: RawText },
    /// Adds a folder to a list value, at the front (the first match wins) or at the end.
    Add {
        name: RawText,
        folder: RawText,
        at_end: bool,
    },
}

impl Action {
    /// The setting it is about.
    pub fn name(&self) -> &RawText {
        match self {
            Action::Set { name, .. } | Action::Unset { name } | Action::Add { name, .. } => name,
        }
    }

    pub fn asked(&self) -> Asked {
        match self {
            Action::Set { .. } => Asked::Set,
            Action::Unset { .. } => Asked::Unset,
            Action::Add { .. } => Asked::Add,
        }
    }
}

/// Which of the three actions, without what was given: that could be a secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Asked {
    Set,
    Unset,
    Add,
}

/// Why there is no line for an action. Never holds the value: it could be a secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refused {
    /// A shell file can't set it: a name is letters, digits and `_`, not starting with a
    /// digit.
    NotAName,
    /// bash keeps the name read-only (`UID`), so no file can change it.
    ReadOnly,
    /// The value holds a newline or another control character, which wouldn't show in the
    /// line the user copies.
    ControlCharacter,
    /// `add` to a name that isn't one of the lists the app knows (spec §10's table).
    NotAList,
    /// `add` of something that isn't a folder's full path, starting with `/`.
    NotAFullPath,
    /// `add` of a folder whose own name holds the character that separates the list's
    /// entries: the list would read it as two.
    HoldsSeparator,
    /// `add` at the end of `INFOPATH`: only the front works, since its last entry is where
    /// the default folders go.
    FrontOnly,
    /// The app's own parser doesn't read the line back as what was asked. No value is known
    /// to do this; it's here so that a line which is wrong is never shown.
    ReadsBackDifferently,
}

/// The names bash keeps read-only (bash(1); checked with bash 5.2: "readonly variable").
const READ_ONLY: [&str; 6] = [
    "BASHOPTS",
    "BASH_VERSINFO",
    "EUID",
    "PPID",
    "SHELLOPTS",
    "UID",
];

/// Settings only bash itself uses (bash(1)): they go in `~/.bashrc`, the file terminals
/// read, and need no `export` (spec §10).
const BASH_OWN: [&str; 13] = [
    "HISTCONTROL",
    "HISTFILE",
    "HISTFILESIZE",
    "HISTIGNORE",
    "HISTSIZE",
    "HISTTIMEFORMAT",
    "PROMPT_COMMAND",
    "PROMPT_DIRTRIM",
    "PS0",
    "PS1",
    "PS2",
    "PS3",
    "PS4",
];

/// Whether `name` is one of bash's own settings, which go in `~/.bashrc`.
pub fn is_bash_own(name: &RawText) -> bool {
    BASH_OWN.iter().any(|own| own.as_bytes() == name.as_bytes())
}

/// The line for `action` in a shell startup file (`~/.profile`, or `~/.bashrc` for bash's
/// own settings), quoted so it gives exactly
/// the value. Some login programs read that file with `sh`, not bash, so the line uses only
/// what both understand.
///
/// `home` is the account's home folder: a folder under it is added as `$HOME/…`, as the
/// stock `~/.profile` writes it.
pub fn shell_line(action: &Action, home: &RawText) -> Result<RawText, Refused> {
    let (Action::Set { name, .. } | Action::Unset { name } | Action::Add { name, .. }) = action;
    if !is_name(name.as_bytes()) {
        return Err(Refused::NotAName);
    }
    if READ_ONLY
        .iter()
        .any(|own| own.as_bytes() == name.as_bytes())
    {
        return Err(Refused::ReadOnly);
    }
    let line = match action {
        Action::Set { name, value } => {
            if has_control_character(value) {
                return Err(Refused::ControlCharacter);
            }
            let export: &[u8] = if is_bash_own(name) { b"" } else { b"export " };
            [export, name.as_bytes(), b"=", &quoted(value.as_bytes())].concat()
        }
        Action::Unset { name } => [b"unset ", name.as_bytes()].concat(),
        Action::Add {
            name,
            folder,
            at_end,
        } => {
            let kind = addable(name, folder, *at_end)?;
            let folder = in_double_quotes(folder.as_bytes(), home.as_bytes());
            add_line(name.as_bytes(), &folder, *at_end, kind.if_unset)
        }
    };
    if reads_back(&line, action, home) {
        Ok(RawText::from(line.as_slice()))
    } else {
        Err(Refused::ReadsBackDifferently)
    }
}

/// The kind of the list `name`, if `folder` can be added to it there.
fn addable(name: &RawText, folder: &RawText, at_end: bool) -> Result<ListKind, Refused> {
    let kind = lists::kind(name.as_bytes()).ok_or(Refused::NotAList)?;
    if has_control_character(folder) {
        return Err(Refused::ControlCharacter);
    }
    if !folder.as_bytes().starts_with(b"/") {
        return Err(Refused::NotAFullPath);
    }
    let separates = |byte: &u8| kind.separators.contains(byte);
    if folder.as_bytes().iter().any(separates) {
        return Err(Refused::HoldsSeparator);
    }
    if at_end && kind.empty == Empty::CountsUnlessLast {
        return Err(Refused::FrontOnly);
    }
    Ok(kind)
}

/// The line that adds `folder`, already written for double quotes, to the list `name`.
fn add_line(name: &[u8], folder: &[u8], at_end: bool, if_unset: IfUnset) -> Vec<u8> {
    // The list as it was, with the `:` that joins it to the folder.
    let earlier = match (if_unset, at_end) {
        (IfUnset::KeepsEmptyEntry, false) => [b":$", name].concat(),
        (IfUnset::KeepsEmptyEntry, true) => [b"$", name, b":"].concat(),
        // `${NAME:+word}` is the word when NAME is set and not empty, else nothing.
        (IfUnset::FolderAlone, false) => [b"${", name, b":+:$", name, b"}"].concat(),
        (IfUnset::FolderAlone, true) => [b"${", name, b":+$", name, b":}"].concat(),
        // `${NAME:-word}` is NAME's value, or the word when it is unset or empty.
        (IfUnset::Defaults(folders), false) => {
            [b":${", name, b":-", folders.as_bytes(), b"}"].concat()
        }
        (IfUnset::Defaults(folders), true) => {
            [b"${", name, b":-", folders.as_bytes(), b"}:"].concat()
        }
    };
    let (first, second) = if at_end {
        (earlier.as_slice(), folder)
    } else {
        (folder, earlier.as_slice())
    };
    [b"export ", name, b"=\"", first, second, b"\""].concat()
}

/// `folder` as written inside double quotes, where `$`, `"`, `\` and a backtick are
/// special: each gets a `\`. The home folder at its start becomes `$HOME`.
fn in_double_quotes(folder: &[u8], home: &[u8]) -> Vec<u8> {
    // A whole folder name has to match: `/home/sam` isn't the start of `/home/samuel`.
    let under_home = folder
        .strip_prefix(home)
        .filter(|rest| home.len() > 1 && (rest.is_empty() || rest.starts_with(b"/")));
    let (mut out, rest) = match under_home {
        Some(rest) => (b"$HOME".to_vec(), rest),
        None => (Vec::new(), folder),
    };
    for &byte in rest {
        if b"$\"\\`".contains(&byte) {
            out.push(b'\\');
        }
        out.push(byte);
    }
    out
}

/// `value` as one shell word: as it is when every character is plain, else in single quotes,
/// where nothing but `'` is special. A `'` ends the quotes, is written `\'`, and starts them
/// again.
fn quoted(value: &[u8]) -> Vec<u8> {
    let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"_-./:,+@%=".contains(byte);
    if !value.is_empty() && value.iter().all(plain) {
        return value.to_vec();
    }
    let mut out = vec![b'\''];
    for &byte in value {
        if byte == b'\'' {
            out.extend_from_slice(br"'\''");
        } else {
            out.push(byte);
        }
    }
    out.push(b'\'');
    out
}

/// Whether `value` holds a control character, one written in UTF-8 included. A value that
/// isn't UTF-8 is checked byte by byte.
fn has_control_character(value: &RawText) -> bool {
    match value.to_str() {
        Some(text) => text.chars().any(char::is_control),
        None => value.as_bytes().iter().any(u8::is_ascii_control),
    }
}

/// Whether the app's parser reads `line` as exactly `action`: one statement, sure to run,
/// with nothing in a set value left for the shell to fill in, and a list that comes out
/// right both when it isn't set yet and when it is.
fn reads_back(line: &[u8], action: &Action, home: &RawText) -> bool {
    let Parsed {
        statements, notes, ..
    } = shell::parse(line);
    // A slice pattern: matches only when there is exactly one statement.
    let [statement] = statements.as_slice() else {
        return false;
    };
    notes.is_empty()
        && match (statement, action) {
            (
                Statement::Assign {
                    name,
                    value,
                    exported,
                    may_not_run: None,
                    ..
                },
                Action::Set {
                    name: asked,
                    value: wanted,
                },
            ) => {
                let read = value.expand(&|_| None);
                name == asked.as_bytes()
                    && *exported != is_bash_own(asked)
                    && read.unknown.is_empty()
                    && read.value == wanted.as_bytes()
            }
            (
                Statement::Assign {
                    name,
                    value,
                    exported: true,
                    may_not_run: None,
                    ..
                },
                Action::Add {
                    name: asked,
                    folder,
                    at_end,
                },
            ) => {
                let Some(kind) = lists::kind(asked.as_bytes()) else {
                    return false;
                };
                let folder = folder.as_bytes();
                // An empty list and one not set give the same in every form used.
                let gives = |earlier: &[u8], wanted: Vec<u8>| {
                    let read = value.expand(&|name| match name {
                        b"HOME" => Some(home.as_bytes().to_vec()),
                        _ if name == asked.as_bytes() => Some(earlier.to_vec()),
                        _ => None,
                    });
                    read.unknown.is_empty() && read.value == wanted
                };
                let joined = |list: &[u8]| {
                    if *at_end {
                        [list, b":", folder].concat()
                    } else {
                        [folder, b":", list].concat()
                    }
                };
                let when_unset = match kind.if_unset {
                    IfUnset::KeepsEmptyEntry => joined(b""),
                    IfUnset::FolderAlone => folder.to_vec(),
                    IfUnset::Defaults(folders) => joined(folders.as_bytes()),
                };
                name == asked.as_bytes()
                    && gives(b"", when_unset)
                    && gives(b"/a:/b", joined(b"/a:/b"))
            }
            (
                Statement::Unset {
                    name,
                    may_not_run: None,
                    ..
                },
                Action::Unset { name: asked },
            ) => name == asked.as_bytes(),
            _ => false,
        }
}

/// One thing to do, in the order it is done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Do {
    OpenFile(RawText),
    /// The file isn't there yet.
    CreateFile(RawText),
    AddLine,
    /// Above this line, which can end the file.
    AddLineAbove(Location),
    /// The only line of a new file.
    OnlyLine,
    ChangeLine(Location),
    DeleteLine(Location),
    /// The line there adds the folder once it exists.
    CreateFolder(Location),
    LogOutAndIn,
    OpenNewTerminal,
    Check,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(name: &str, value: impl Into<RawText>) -> Result<RawText, Refused> {
        let action = Action::Set {
            name: RawText::from(name),
            value: value.into(),
        };
        shell_line(&action, &RawText::from("/home/sam"))
    }

    fn add(name: &str, folder: impl Into<RawText>, at_end: bool) -> Result<RawText, Refused> {
        let action = Action::Add {
            name: RawText::from(name),
            folder: folder.into(),
            at_end,
        };
        shell_line(&action, &RawText::from("/home/sam"))
    }

    /// The lines that add `folder` at the front and at the end.
    fn add_lines(name: &str, folder: &str) -> [String; 2] {
        [false, true].map(|at_end| {
            let line = add(name, folder, at_end).unwrap();
            line.to_string_lossy().into_owned()
        })
    }

    fn line(name: &str, value: &str) -> String {
        set(name, value).unwrap().to_string_lossy().into_owned()
    }

    #[test]
    fn plain_values_stand_as_they_are() {
        assert_eq!(line("EDITOR", "nano"), "export EDITOR=nano");
        assert_eq!(
            line("JAVA_HOME", "/opt/jdk-21.0"),
            "export JAVA_HOME=/opt/jdk-21.0"
        );
    }

    #[test]
    fn anything_else_is_in_single_quotes() {
        assert_eq!(line("A", "two words"), "export A='two words'");
        assert_eq!(line("A", "it's"), r"export A='it'\''s'");
        // Not filled in by the shell: the value is what was asked, to the letter.
        assert_eq!(line("A", "$HOME/x"), "export A='$HOME/x'");
        assert_eq!(line("A", "~/x"), "export A='~/x'");
        assert_eq!(line("A", "a#b;c"), "export A='a#b;c'");
        assert_eq!(line("A", "café"), "export A='café'");
        assert_eq!(line("A", ""), "export A=''");
    }

    #[test]
    fn unset_is_its_own_line() {
        let unset = |name: &str| {
            let action = Action::Unset {
                name: RawText::from(name),
            };
            shell_line(&action, &RawText::from("/home/sam"))
        };
        assert_eq!(unset("EDITOR"), Ok(RawText::from("unset EDITOR")));
        assert_eq!(unset("-f"), Err(Refused::NotAName));
    }

    #[test]
    fn a_name_a_shell_file_cant_set_is_refused() {
        for name in ["", "1A", "A-B", "A B", "A=B", "A;rm", "É"] {
            assert_eq!(set(name, "x"), Err(Refused::NotAName), "{name}");
        }
    }

    #[test]
    fn a_name_bash_keeps_read_only_is_refused() {
        for name in READ_ONLY {
            assert_eq!(set(name, "5"), Err(Refused::ReadOnly), "{name}");
        }
    }

    #[test]
    fn bash_own_settings_have_no_export() {
        assert_eq!(line("HISTSIZE", "5000"), "HISTSIZE=5000");
        assert_eq!(line("PS1", r"\w\$ "), r"PS1='\w\$ '");
    }

    #[test]
    fn a_control_character_is_refused() {
        for value in ["a\nb", "a\tb", "\r", "\u{1b}[31m", "\u{7f}", "\u{85}"] {
            assert_eq!(set("A", value), Err(Refused::ControlCharacter), "{value:?}");
        }
        let not_utf8: &[u8] = b"\xff\n";
        assert_eq!(set("A", not_utf8), Err(Refused::ControlCharacter));
    }

    #[test]
    fn a_folder_is_added_at_the_front_or_the_end() {
        for name in ["PATH", "MANPATH", "CDPATH"] {
            let [front, end] = add_lines(name, "/opt/x/bin");
            assert_eq!(front, format!("export {name}=\"/opt/x/bin:${name}\""));
            assert_eq!(end, format!("export {name}=\"${name}:/opt/x/bin\""));
        }
    }

    #[test]
    fn a_list_that_may_be_unset_gets_no_empty_entry() {
        assert_eq!(
            add_lines("LD_LIBRARY_PATH", "/f"),
            [
                r#"export LD_LIBRARY_PATH="/f${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}""#,
                r#"export LD_LIBRARY_PATH="${LD_LIBRARY_PATH:+$LD_LIBRARY_PATH:}/f""#,
            ]
        );
        assert_eq!(
            add_lines("XDG_DATA_DIRS", "/f"),
            [
                r#"export XDG_DATA_DIRS="/f:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}""#,
                r#"export XDG_DATA_DIRS="${XDG_DATA_DIRS:-/usr/local/share:/usr/share}:/f""#,
            ]
        );
        assert_eq!(
            add_lines("XDG_CONFIG_DIRS", "/f"),
            [
                r#"export XDG_CONFIG_DIRS="/f:${XDG_CONFIG_DIRS:-/etc/xdg}""#,
                r#"export XDG_CONFIG_DIRS="${XDG_CONFIG_DIRS:-/etc/xdg}:/f""#,
            ]
        );
    }

    #[test]
    fn a_folder_under_home_is_written_with_home() {
        let front = |folder: &str| add_lines("PATH", folder)[0].clone();
        assert_eq!(front("/home/sam/bin"), r#"export PATH="$HOME/bin:$PATH""#);
        assert_eq!(front("/home/sam"), r#"export PATH="$HOME:$PATH""#);
        // Another folder whose name only starts the same.
        assert_eq!(
            front("/home/samuel/bin"),
            r#"export PATH="/home/samuel/bin:$PATH""#
        );
        // Every folder is under `/`: `$HOME` would say nothing.
        let action = Action::Add {
            name: RawText::from("PATH"),
            folder: RawText::from("/bin"),
            at_end: false,
        };
        assert_eq!(
            shell_line(&action, &RawText::from("/")),
            Ok(RawText::from(r#"export PATH="/bin:$PATH""#))
        );
    }

    #[test]
    fn what_double_quotes_treat_specially_is_escaped() {
        assert_eq!(
            add_lines("PATH", r#"/a b/$c/"d"/`e`/\f"#)[0],
            r#"export PATH="/a b/\$c/\"d\"/\`e\`/\\f:$PATH""#
        );
    }

    #[test]
    fn what_cant_be_added_is_refused() {
        let refused = |name, folder, at_end| add(name, folder, at_end).unwrap_err();
        assert_eq!(refused("EDITOR", "/f", false), Refused::NotAList);
        assert_eq!(refused("A-B", "/f", false), Refused::NotAName);
        for folder in ["", "bin", "~/bin", "$HOME/bin"] {
            assert_eq!(refused("PATH", folder, false), Refused::NotAFullPath);
        }
        assert_eq!(refused("PATH", "/a:/b", false), Refused::HoldsSeparator);
        assert_eq!(refused("PATH", "/a\nb", false), Refused::ControlCharacter);
        // `;` separates only in LD_LIBRARY_PATH.
        assert_eq!(
            refused("LD_LIBRARY_PATH", "/a;b", false),
            Refused::HoldsSeparator
        );
        assert!(add("PATH", "/a;b", false).is_ok());
        assert_eq!(refused("INFOPATH", "/f", true), Refused::FrontOnly);
        assert_eq!(
            add("INFOPATH", "/f", false),
            Ok(RawText::from(r#"export INFOPATH="/f:$INFOPATH""#))
        );
    }

    /// Every value of up to three of the bytes that mean something to a shell, and a byte
    /// that isn't UTF-8.
    fn short_values() -> Vec<Vec<u8>> {
        const BYTES: &[u8] = b"aA=$({})`'\"\\ ;&|<>#~:-+!*?[0\xff";
        let mut values: Vec<Vec<u8>> = vec![Vec::new()];
        let mut from = 0;
        for _ in 0..3 {
            let to = values.len();
            for index in from..to {
                for &byte in BYTES {
                    let mut longer = values[index].clone();
                    longer.push(byte);
                    values.push(longer);
                }
            }
            from = to;
        }
        values
    }

    #[test]
    fn every_short_value_reads_back() {
        // `shell_line` gives a line only if it reads back.
        for value in short_values() {
            let line = set("A", value.as_slice());
            assert!(line.is_ok(), "{:?}", String::from_utf8_lossy(&value));
        }
    }

    #[test]
    fn every_short_folder_reads_back() {
        for value in short_values() {
            let folder = [b"/", value.as_slice()].concat();
            for name in ["PATH", "LD_LIBRARY_PATH", "XDG_DATA_DIRS"] {
                let separators = lists::kind(name.as_bytes()).unwrap().separators;
                let separated = folder.iter().any(|byte| separators.contains(byte));
                for at_end in [false, true] {
                    let line = add(name, folder.as_slice(), at_end);
                    let expected = if separated {
                        line == Err(Refused::HoldsSeparator)
                    } else {
                        line.is_ok()
                    };
                    assert!(expected, "{name} {:?}", String::from_utf8_lossy(&folder));
                }
            }
        }
    }
}
