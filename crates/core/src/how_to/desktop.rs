//! What the desktop login runs after `~/.profile` (spec §10, `how-to`; §12). The app doesn't
//! read these files as it reads the others until M6: it searches the desktop's own scripts
//! for the name, and says which other files it didn't look into.

use serde::{Deserialize, Serialize};

use super::{Action, is_bash_own};
use crate::RawText;
use crate::startup::word::is_name;

/// What was found of the desktop login's files.
#[derive(Debug, Clone, Default)]
pub struct Desktop {
    /// The scripts in `/etc/X11/Xsession.d` that the login runs, in its order.
    pub scripts: Vec<Script>,
    /// `/etc/xprofile`, `~/.xprofile` and `~/.xsessionrc`: those that exist.
    pub others: Vec<RawText>,
}

/// One of the desktop's scripts.
#[derive(Debug, Clone)]
pub struct Script {
    pub path: RawText,
    /// `None` if it couldn't be read.
    pub text: Option<Vec<u8>>,
}

/// What the desktop does after the line.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AfterInDesktop {
    /// The desktop's scripts that mention the name: they may set it again.
    pub mentioned_in: Vec<RawText>,
    /// Files the login reads that the app didn't look into.
    pub not_checked: Vec<RawText>,
}

/// What `desktop` does after `action`'s line.
pub(super) fn after(action: &Action, desktop: &Desktop) -> AfterInDesktop {
    let (Action::Set { name, .. } | Action::Unset { name } | Action::Add { name, .. }) = action;
    // Only bash uses its own settings: what the desktop does with them changes nothing.
    if is_bash_own(name) {
        return AfterInDesktop::default();
    }
    let mut after = AfterInDesktop::default();
    for script in &desktop.scripts {
        match &script.text {
            Some(text) if mentions(text, name.as_bytes()) => {
                after.mentioned_in.push(script.path.clone());
            }
            Some(_) => {}
            None => after.not_checked.push(script.path.clone()),
        }
    }
    after.not_checked.extend(desktop.others.iter().cloned());
    after
}

/// Whether `text` has `name` as a whole word outside comments (`GTK_MODULES` isn't in
/// `$GTK3_MODULES`, nor in `XGTK_MODULES`).
fn mentions(text: &[u8], name: &[u8]) -> bool {
    text.split(|&byte| byte == b'\n').any(|line| {
        without_comment(line)
            // Split at everything a name can't hold, so each piece is a whole word.
            .split(|&byte| !(byte.is_ascii_alphanumeric() || byte == b'_'))
            .any(|word| is_name(word) && word == name)
    })
}

/// `line` up to its comment: a `#` at the start of a word, outside quotes. A quote left
/// open on an earlier line isn't seen, which at worst reads a comment as code: a warning
/// too many, never one too few.
fn without_comment(line: &[u8]) -> &[u8] {
    let mut quote: Option<u8> = None;
    let mut before = b' ';
    for (index, &byte) in line.iter().enumerate() {
        match (quote, byte) {
            (Some(open), _) if byte == open => quote = None,
            (Some(_), _) => {}
            (None, b'\'' | b'"') => quote = Some(byte),
            (None, b'#') if before.is_ascii_whitespace() || before == b';' => {
                return &line[..index];
            }
            (None, _) => {}
        }
        before = byte;
    }
    line
}

#[cfg(test)]
mod tests {
    use super::super::place::tests::set;
    use super::*;

    fn desktop(scripts: &[(&str, Option<&str>)]) -> Desktop {
        Desktop {
            scripts: scripts
                .iter()
                .map(|(path, text)| Script {
                    path: (*path).into(),
                    text: text.map(|text| text.as_bytes().to_vec()),
                })
                .collect(),
            others: Vec::new(),
        }
    }

    #[test]
    fn a_name_is_found_as_a_whole_word_outside_comments() {
        for text in [
            "export GTK_MODULES",
            "x=1; GTK_MODULES=$GTK_MODULES:$1",
            "echo \"a # b\" $GTK_MODULES",
            "[ -z \"${GTK_MODULES#x}\" ]",
        ] {
            assert!(mentions(text.as_bytes(), b"GTK_MODULES"), "{text}");
        }
        for text in [
            "export GTK3_MODULES",
            "MY_GTK_MODULES=1",
            "GTK_MODULES_X=1",
            "# sets GTK_MODULES",
            "true # GTK_MODULES",
            "",
        ] {
            assert!(!mentions(text.as_bytes(), b"GTK_MODULES"), "{text}");
        }
    }

    #[test]
    fn scripts_that_mention_it_and_files_not_looked_into_are_named() {
        let mut desktop = desktop(&[
            ("/x/10a", Some("export A=1")),
            ("/x/20b", Some("export B=1")),
            ("/x/30c", None),
        ]);
        desktop.others = vec!["/home/u/.xsessionrc".into()];
        let after = after(&set("A"), &desktop);
        assert_eq!(after.mentioned_in, ["/x/10a"].map(RawText::from));
        let not_checked = ["/x/30c", "/home/u/.xsessionrc"].map(RawText::from);
        assert_eq!(after.not_checked, not_checked);
    }

    #[test]
    fn nothing_is_said_for_bash_own_settings() {
        let mut desktop = desktop(&[("/x/10a", Some("HISTSIZE=1"))]);
        desktop.others = vec!["/home/u/.xsessionrc".into()];
        assert_eq!(after(&set("HISTSIZE"), &desktop), AfterInDesktop::default());
    }
}
