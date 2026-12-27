//! A server shown in the window (spec §7.4): its name, and what can go wrong on the way to
//! it. Facts only: the words are in the words crate, the work in `collect-remote`.

use serde::Serialize;

/// What one types after `ssh`: a name from `~/.ssh/config`, `sam@server`, or
/// `ssh://sam@server:2222`. Only made by [`ServerName::parse`], so one that exists is safe
/// to hand to `ssh`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct ServerName(String);

impl ServerName {
    /// `typed` without the spaces around it. `None` when `ssh` could take it for something
    /// else: an option (`-…`), several words, or signs a shell gives a meaning to (a
    /// `ProxyCommand` in the user's config passes the name to one).
    pub fn parse(typed: &str) -> Option<Self> {
        let name = typed.trim();
        let plain = |c: char| c.is_alphanumeric() || "@.-_:/[]%+".contains(c);
        (!name.is_empty() && !name.starts_with('-') && name.chars().all(plain))
            .then(|| ServerName(name.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Why a server's settings can't be shown. Text from `ssh` or the server is carried as it
/// came, to be shown as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// The user name or password was wrong, or the password window was closed: `ssh` says
    /// the same for both.
    LoginRefused,
    /// Nothing here can ask for a password in a window.
    NoPasswordWindow,
    /// Never connected to before: to be agreed to. Its key's fingerprint, when `ssh` gave it.
    NewServer {
        fingerprint: Option<String>,
    },
    /// The server's key isn't the one `ssh` remembers: its warning.
    KeyChanged(String),
    /// No connection, or it was lost: what `ssh` said.
    NoAnswer(String),
    /// The server took too long over an answer.
    TooSlow,
    /// This computer's program can't run on that processor.
    OtherProcessor {
        there: String,
        here: String,
    },
    /// The program that is copied isn't beside this one.
    NoProgramHere,
    NotCopied(String),
    /// Copied, but it doesn't start there.
    DoesNotRun(String),
    /// Its answer isn't one this version knows.
    NotUnderstood(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_what_ssh_takes_and_nothing_else() {
        for good in ["server", " sam@server ", "ssh://sam@[::1]:2222", "10.0.0.2"] {
            let name = ServerName::parse(good).unwrap();
            assert_eq!(name.as_str(), good.trim());
        }
        for bad in [
            "",
            "  ",
            "-oProxyCommand=x",
            "a b",
            "a;b",
            "$(x)",
            "a'b",
            "a\nb",
        ] {
            assert_eq!(ServerName::parse(bad), None, "{bad:?}");
        }
    }
}
