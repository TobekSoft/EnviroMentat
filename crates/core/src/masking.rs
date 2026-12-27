//! Which variables may hold secrets, and how they are shown until revealed (spec §2.4, §11).
//!
//! A heuristic, so it errs on the side of masking. The rule is spec §11's: the name
//! (by fragment, less a short list of names known to be safe), or a password in a URL
//! in any of the values, whatever the name. What is made from such a value is hidden too:
//! `startup::stack` follows that, since it fills the values in.

use crate::RawText;
use crate::model::{Doubt, Layer, Note, Snapshot, Unknown};

/// Name fragments that mark a variable as possibly secret, matched anywhere in the
/// name, ignoring ASCII case (spec §11). `PASSWORD` is covered by `PASS`, but listed
/// so the list reads as the spec does.
const SENSITIVE_FRAGMENTS: &[&str] = &[
    "KEY",
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "PASS",
    "CREDENTIAL",
    "AUTH",
];

/// Names that contain a fragment but are known not to hold secrets, matched exactly,
/// case included (names are case-sensitive: `ssh_auth_sock` is another variable). Each
/// was a false alarm seen on a real desktop; add a name only when seen.
const KNOWN_SAFE: &[&str] = &[
    "SSH_AUTH_SOCK",     // the SSH agent's socket: a path
    "XAUTHORITY",        // the X authority file: a path
    "CARGO_PKG_AUTHORS", // author names from Cargo.toml, set by cargo for builds
    // A one-time token a launched app uses to bring its window to the front (seen
    // 2026-12-12): a token, but it unlocks nothing else.
    "XDG_ACTIVATION_TOKEN",
];

/// What a masked value shows. Always the same length, so it doesn't give away the
/// real value's length.
pub const MASK: &str = "••••••••";

/// Whether a variable with this name and these layers may hold a secret (spec §11).
pub fn is_sensitive(name: &RawText, layers: &[Layer]) -> bool {
    // `filter_map` keeps the layers that have a value, and gives the value itself.
    by_name(name.as_bytes())
        || layers
            .iter()
            .filter_map(|layer| layer.value.as_ref())
            .any(|value| has_password_in_url(value.as_bytes()))
}

/// Whether `value`, that of the variable `name`, may be a secret by the same rule.
pub fn is_secret(name: &[u8], value: &[u8]) -> bool {
    by_name(name) || has_password_in_url(value)
}

fn by_name(name: &[u8]) -> bool {
    !KNOWN_SAFE.iter().any(|safe| name == safe.as_bytes())
        && SENSITIVE_FRAGMENTS
            .iter()
            .any(|fragment| contains_ignoring_ascii_case(name, fragment.as_bytes()))
}

/// Whether `value` holds a URL with a password: `scheme://user:password@host`. Only the
/// part between `://` and the next `/`, `?` or `#` counts (the authority), so an `@`
/// in a path, or a `:` after the `@` (a port), isn't taken for one. An empty password
/// (`user:@host`) gives nothing away.
fn has_password_in_url(value: &[u8]) -> bool {
    let mut rest = value;
    while let Some(at) = find(rest, b"://") {
        let has_scheme = at > 0 && rest[at - 1].is_ascii_alphanumeric();
        let after = &rest[at + 3..];
        let authority_len = after
            .iter()
            .position(|&b| matches!(b, b'/' | b'?' | b'#'))
            .unwrap_or(after.len());
        let authority = &after[..authority_len];
        // The user part ends at the last `@`; a password follows its first `:`.
        if has_scheme && let Some(user_end) = authority.iter().rposition(|&b| b == b'@') {
            let user = &authority[..user_end];
            if let Some(colon) = user.iter().position(|&b| b == b':')
                && colon + 1 < user.len()
            {
                return true;
            }
        }
        rest = after;
    }
    false
}

/// Where `needle` first appears in `haystack`.
pub(crate) fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// The snapshot with every value of every sensitive variable replaced by [`MASK`],
/// for output that leaves the app (spec §2.4: no unmasked secrets in "copy" output
/// unless revealed). A note says how many were masked.
///
/// A masked value is a real string, so the result is still a valid `Snapshot`; the
/// variable's `sensitive` flag and the note say it isn't the real value. An unset
/// layer stays unset: that it is unset gives nothing away.
//
// Takes the snapshot by value (a "move"): the caller hands it over, so the secrets
// are overwritten in place rather than copied first. A caller that still needs the
// original passes `snapshot.clone()`.
pub fn masked(mut snapshot: Snapshot) -> Snapshot {
    let mut count = 0;
    for var in snapshot.vars.iter_mut().filter(|var| var.sensitive) {
        let mut any = false;
        // `iter_mut` and `if let Some(value) = &mut ...` borrow mutably, so the value
        // can be replaced where it is.
        for layer in &mut var.layers {
            layer.doubts = hidden_doubts(&layer.doubts);
            if let Some(value) = &mut layer.value {
                *value = RawText::from(MASK);
                any = true;
            }
        }
        if any {
            count += 1;
        }
    }
    if count > 0 {
        snapshot.notes.push(Note::Masked { count });
    }
    snapshot
}

/// The doubts of a value that is hidden, without its text: a part known only when it runs
/// is named as written (`$(echo …)`, `${PASS:=…}`), and that may hold the secret.
pub fn hidden_doubts(doubts: &[Doubt]) -> Vec<Doubt> {
    let hide = |part: &Unknown| match part {
        Unknown::Runtime(_) => Unknown::Runtime(RawText::from(MASK)),
        named => named.clone(),
    };
    doubts
        .iter()
        .map(|doubt| match doubt {
            Doubt::PartlyKnown(parts) => {
                let mut hidden: Vec<Unknown> = parts.iter().map(hide).collect();
                // Several would read the same.
                hidden.dedup();
                Doubt::PartlyKnown(hidden)
            }
            other => other.clone(),
        })
        .collect()
}

fn contains_ignoring_ascii_case(haystack: &[u8], needle: &[u8]) -> bool {
    // `windows(n)` yields every run of `n` neighbouring bytes, overlapping. It panics
    // when `n` is 0; the only needles are the non-empty fragments above.
    haystack
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Layer, Origin, Provenance};

    fn sensitive(name: &str) -> bool {
        is_sensitive(&RawText::from(name), &[])
    }

    /// Whether a variable named `name` with one layer holding `value` is sensitive.
    fn sensitive_with(name: &str, value: &str) -> bool {
        let layer = Layer {
            origin: Origin::Profile,
            location: None,
            via: Vec::new(),
            value: Some(RawText::from(value)),
            provenance: Provenance::Parsed,
            doubts: vec![],
            skipped: None,
            effect: crate::model::Effect::Replaces,
        };
        is_sensitive(&RawText::from(name), &[layer])
    }

    #[test]
    fn names_with_a_fragment_are_sensitive() {
        for name in [
            "API_KEY",
            "GITHUB_TOKEN",
            "AWS_SECRET_ACCESS_KEY",
            "DB_PASSWORD",
            "PGPASSFILE",
            "GOOGLE_APPLICATION_CREDENTIALS",
            "BASIC_AUTH",
        ] {
            assert!(sensitive(name), "{name}");
        }
    }

    #[test]
    fn case_is_ignored() {
        assert!(sensitive("my_api_key"));
        assert!(sensitive("Token"));
    }

    #[test]
    fn known_safe_names_are_not_sensitive() {
        for name in [
            "SSH_AUTH_SOCK",
            "XAUTHORITY",
            "CARGO_PKG_AUTHORS",
            "XDG_ACTIVATION_TOKEN",
        ] {
            assert!(!sensitive(name), "{name}");
        }
    }

    #[test]
    fn known_safe_names_match_exactly_case_included() {
        // Names are case-sensitive: `ssh_auth_sock` is another variable.
        for name in ["ssh_auth_sock", "SSH_AUTH_SOCK_TOKEN", "MY_XAUTHORITY"] {
            assert!(sensitive(name), "{name}");
        }
    }

    #[test]
    fn a_password_in_a_url_is_sensitive_whatever_the_name() {
        for value in [
            "postgres://app:fixture-pw@db.example/app",
            "http://u:fixture-pw@proxy.example:3128",
            "/opt/x:https://u:fixture-pw@h.example",
        ] {
            assert!(sensitive_with("DATABASE_URL", value), "{value}");
        }
        // The safe list doesn't override it.
        assert!(sensitive_with(
            "SSH_AUTH_SOCK",
            "http://u:fixture-pw@h.example"
        ));
    }

    #[test]
    fn urls_without_a_password_are_not_sensitive() {
        for value in [
            "https://example.com/a:b@c",
            "ssh://git@host.example:22/repo",
            "https://user@host.example",
            "https://user:@host.example",
            "git@host.example:repo.git",
            "http://[::1]:8080/",
            "://u:p@h",
            "",
        ] {
            assert!(!sensitive_with("SOME_URL", value), "{value}");
        }
    }

    #[test]
    fn ordinary_names_are_not_sensitive() {
        for name in ["PATH", "HOME", "LANG", "XDG_DATA_DIRS", "EDITOR", ""] {
            assert!(!sensitive(name), "{name}");
        }
    }

    mod masked {
        use super::super::*;
        use crate::model::{
            Context, Doubt, Host, Layer, Origin, Provenance, Source, SystemInfo, Unknown, UserMode,
            Var,
        };
        use std::time::SystemTime;

        fn var(name: &str, values: &[Option<&str>]) -> Var {
            let layers = values
                .iter()
                .map(|value| Layer {
                    origin: Origin::Profile,
                    location: None,
                    via: Vec::new(),
                    value: value.map(RawText::from),
                    provenance: Provenance::Parsed,
                    doubts: vec![],
                    skipped: None,
                    effect: crate::model::Effect::Replaces,
                })
                .collect();
            Var::new(RawText::from(name), layers)
        }

        fn snapshot(vars: Vec<Var>) -> Snapshot {
            Snapshot {
                captured_at: SystemTime::UNIX_EPOCH,
                context: Context {
                    host: Host::Local,
                    user: UserMode::Current,
                    source: Source::Desktop,
                },
                system: SystemInfo::default(),
                vars,
                notes: vec![],
            }
        }

        fn values(var: &Var) -> Vec<Option<String>> {
            var.layers
                .iter()
                .map(|l| l.value.as_ref().map(|v| v.to_string_lossy().into_owned()))
                .collect()
        }

        #[test]
        fn every_layer_of_a_sensitive_var_is_masked() {
            let out = masked(snapshot(vec![var(
                "API_TOKEN",
                &[Some("fixture-old"), None, Some("fixture-new")],
            )]));
            assert_eq!(
                values(&out.vars[0]),
                [Some(MASK.to_string()), None, Some(MASK.to_string())]
            );
        }

        #[test]
        fn a_doubt_doesnt_keep_the_text() {
            let mut token = var("API_TOKEN", &[Some("$(echo hunter2)")]);
            token.layers[0].doubts = vec![Doubt::PartlyKnown(vec![
                Unknown::FromLogin(RawText::from("PATH")),
                Unknown::Runtime(RawText::from("$(echo hunter2)")),
            ])];
            let out = masked(snapshot(vec![token]));
            assert_eq!(
                out.vars[0].layers[0].doubts,
                [Doubt::PartlyKnown(vec![
                    Unknown::FromLogin(RawText::from("PATH")),
                    Unknown::Runtime(RawText::from(MASK)),
                ])]
            );
        }

        #[test]
        fn ordinary_vars_are_untouched() {
            let out = masked(snapshot(vec![var("LANG", &[Some("C")])]));
            assert_eq!(values(&out.vars[0]), [Some("C".to_string())]);
            assert!(out.notes.is_empty());
        }

        #[test]
        fn a_note_counts_the_masked_settings() {
            let out = masked(snapshot(vec![
                var("A_KEY", &[Some("fixture")]),
                var("B_SECRET", &[Some("fixture")]),
                var("C_TOKEN", &[None]),
                var("PATH", &[Some("/bin")]),
            ]));
            assert_eq!(out.notes, [Note::Masked { count: 2 }]);
        }

        #[test]
        fn no_secret_reaches_the_json() {
            let out = masked(snapshot(vec![var(
                "DB_PASSWORD",
                &[Some("fixture-hunter2")],
            )]));
            let json = serde_json::to_string(&out).unwrap();
            assert!(!json.contains("hunter2"), "{json}");
        }
    }

    #[test]
    fn non_utf8_names_are_still_checked() {
        assert!(is_sensitive(&RawText::from(&b"\xffSECRET"[..]), &[]));
        assert!(!is_sensitive(&RawText::from(&b"\xffPATH"[..]), &[]));
    }
}
