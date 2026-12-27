//! The words for a server shown in the window, and for what goes wrong on the way to it
//! (spec §7.4).

use enviromentat_core::server::{ServerName, Trouble};

use crate::get;

/// Said for as long as a server is shown.
pub fn band(server: &ServerName) -> String {
    get("server-band", &[("server", server.as_str().into())])
}

/// The CLI was copied there.
pub fn copied() -> String {
    get("server-copied", &[])
}

/// Why `PATH` can't be changed while a server is shown.
pub fn paths_here_only() -> String {
    get("server-paths-here-only", &[])
}

/// What was typed isn't a server's name.
pub fn not_a_name() -> String {
    get("server-not-a-name", &[])
}

/// The app's list of servers can't be read, so it's left as it is.
pub fn list_not_read(file: &str, error: &str) -> String {
    get(
        "server-list-not-read",
        &[("file", file.into()), ("error", error.into())],
    )
}

/// Why the server can't be shown, in paragraphs. What `ssh` or the server said is apart:
/// [`said`].
pub fn trouble(trouble: &Trouble, server: &ServerName) -> Vec<String> {
    let about = |id| get(id, &[("server", server.as_str().into())]);
    let one = |id| vec![about(id)];
    match trouble {
        Trouble::LoginRefused => one("server-login-refused"),
        Trouble::NoPasswordWindow => one("server-no-password-window"),
        Trouble::NewServer { fingerprint } => {
            let key = fingerprint
                .as_ref()
                .map(|key| get("server-new-key", &[("fingerprint", key.clone().into())]));
            [
                Some(about("server-new")),
                key,
                Some(about("server-new-agree")),
            ]
            .into_iter()
            .flatten()
            .collect()
        }
        Trouble::KeyChanged(_) => one("server-key-changed"),
        Trouble::NoAnswer(_) => one("server-no-answer"),
        Trouble::TooSlow => one("server-too-slow"),
        Trouble::OtherProcessor { there, here } => vec![get(
            "server-other-processor",
            &[
                ("server", server.as_str().into()),
                ("there", there.clone().into()),
                ("here", here.clone().into()),
            ],
        )],
        Trouble::NoProgramHere => one("server-no-program"),
        Trouble::NotCopied(_) => one("server-not-copied"),
        Trouble::DoesNotRun(_) => one("server-does-not-run"),
        Trouble::NotUnderstood(_) => one("server-not-understood"),
    }
}

/// What `ssh` or the server said about it, as it came.
pub fn said(trouble: &Trouble) -> Option<&str> {
    let said = match trouble {
        Trouble::KeyChanged(said)
        | Trouble::NoAnswer(said)
        | Trouble::NotCopied(said)
        | Trouble::DoesNotRun(said)
        | Trouble::NotUnderstood(said) => said.trim(),
        _ => "",
    };
    (!said.is_empty()).then_some(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_trouble_has_words_with_the_server_in_them() {
        let server = ServerName::parse("sam@server").unwrap();
        let text = || "x".to_string();
        let all = [
            Trouble::LoginRefused,
            Trouble::NoPasswordWindow,
            Trouble::NewServer {
                fingerprint: Some(text()),
            },
            Trouble::KeyChanged(text()),
            Trouble::NoAnswer(text()),
            Trouble::TooSlow,
            Trouble::OtherProcessor {
                there: text(),
                here: text(),
            },
            Trouble::NoProgramHere,
            Trouble::NotCopied(text()),
            Trouble::DoesNotRun(text()),
            Trouble::NotUnderstood(text()),
        ];
        for one in &all {
            for words in trouble(one, &server) {
                // A missing entry, or a gap left unfilled, shows as its id or `{$…}`.
                assert!(words.contains(' ') && !words.contains("{$"), "{words}");
            }
        }
        assert_eq!(trouble(&all[2], &server).len(), 3);
        assert_eq!(said(&all[4]), Some("x"));
        assert_eq!(said(&Trouble::TooSlow), None);
    }
}
