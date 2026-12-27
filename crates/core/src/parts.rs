//! A value split into what is known and what isn't (spec §10, Values in words): the text a
//! program will get, and in its place each part only a login or a running shell can give.
//!
//! A layer's value keeps an unknown part as written (`/home/u/bin:$PATH`), and its
//! `PartlyKnown` doubt names it; this finds each one in the text again.

use crate::RawText;
use crate::model::{Doubt, Unknown};
use crate::startup::word::closing_brace;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValuePart {
    Known(RawText),
    Unknown {
        what: Unknown,
        /// What the line does about the name being unset, when it says.
        when_unset: Option<WhenUnset>,
    },
}

/// What a reference gives when its name isn't set (or, for `+`, when it is).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhenUnset {
    /// `${NAME:-word}`: this text instead.
    Text(RawText),
    /// `${NAME:-word}`, the word itself needing the shell: something else instead.
    SomethingElse,
    /// `${NAME:+word}`: nothing; the word is there only when the name is set.
    Nothing,
}

/// `value` in parts, in order. `doubts` are its layer's: only the parts they call unknown
/// are looked for. `home` is what `$HOME` stands for in a `${NAME:-$HOME/x}`.
///
/// A name quoted so the shell leaves it alone (`'$PATH'`) can't be told from a reference
/// here, when the same value also refers to it: accepted, no stock file does that.
pub fn value_parts(value: &RawText, doubts: &[Doubt], home: &RawText) -> Vec<ValuePart> {
    let unknown: Vec<&Unknown> = doubts
        .iter()
        .filter_map(|doubt| match doubt {
            Doubt::PartlyKnown(parts) => Some(parts),
            _ => None,
        })
        .flatten()
        .collect();
    let bytes = value.as_bytes();
    let mut parts = Vec::new();
    let mut known = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        // The longest match: a `$(…)` may hold a `$NAME` that is unknown elsewhere too.
        let found = unknown
            .iter()
            .filter_map(|what| {
                let (len, when_unset) = match_at(&bytes[i..], what, home)?;
                Some((len, *what, when_unset))
            })
            .max_by_key(|(len, _, _)| *len);
        let Some((len, what, when_unset)) = found else {
            known.push(bytes[i]);
            i += 1;
            continue;
        };
        if !known.is_empty() {
            // `take` leaves an empty Vec behind, ready for the next known part.
            parts.push(ValuePart::Known(RawText::from(std::mem::take(&mut known))));
        }
        parts.push(ValuePart::Unknown {
            what: what.clone(),
            when_unset,
        });
        i += len;
    }
    if !known.is_empty() {
        parts.push(ValuePart::Known(RawText::from(known)));
    }
    parts
}

/// Whether `rest` starts with `what` as written: how long it is, and what it says about the
/// name being unset.
fn match_at(rest: &[u8], what: &Unknown, home: &RawText) -> Option<(usize, Option<WhenUnset>)> {
    let name = match what {
        Unknown::Runtime(source) => {
            let source = source.as_bytes();
            return (!source.is_empty() && rest.starts_with(source))
                .then_some((source.len(), None));
        }
        Unknown::FromLogin(name) | Unknown::Unseen(name) => name.as_bytes(),
    };
    let after = rest.strip_prefix(b"$")?;
    let goes_on = |bytes: &[u8]| {
        bytes
            .first()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
    };
    if let Some(tail) = after.strip_prefix(name) {
        // `$PATHS` isn't `$PATH`.
        return (!goes_on(tail)).then_some((1 + name.len(), None));
    }
    let inside = after.strip_prefix(b"{")?;
    let end = closing_brace(inside)?;
    let op = inside[..end].strip_prefix(name)?;
    if goes_on(op) {
        return None;
    }
    // `$`, `{`, what's inside, `}`.
    let len = end + 3;
    let when_unset = match op {
        [b':', b'-', word @ ..] | [b'-', word @ ..] => default_word(word, home),
        [b':', b'+', ..] | [b'+', ..] => Some(WhenUnset::Nothing),
        _ => None,
    };
    Some((len, when_unset))
}

/// The word of a `${NAME:-word}`, with `$HOME` filled in; one that still needs the shell is
/// only said to be something else, not shown half worked out.
fn default_word(word: &[u8], home: &RawText) -> Option<WhenUnset> {
    let mut out = Vec::new();
    let mut rest = word;
    while let Some(first) = rest.first() {
        let after_home = rest
            .strip_prefix(b"${HOME}")
            .or_else(|| rest.strip_prefix(b"$HOME"));
        match after_home {
            Some(tail)
                if rest.starts_with(b"${")
                    || !tail
                        .first()
                        .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_') =>
            {
                out.extend_from_slice(home.as_bytes());
                rest = tail;
            }
            _ if b"$`\"'\\~".contains(first) => return Some(WhenUnset::SomethingElse),
            _ => {
                out.push(*first);
                rest = &rest[1..];
            }
        }
    }
    // `${NAME:-}`: nothing instead, as a plain `$NAME` gives.
    (!out.is_empty()).then(|| WhenUnset::Text(RawText::from(out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(text: &str) -> RawText {
        RawText::from(text)
    }

    /// The parts in short form: known text as it is, unknown parts in `<…>`.
    fn parts(value: &str, unknown: &[Unknown]) -> String {
        let doubts = [Doubt::PartlyKnown(unknown.to_vec())];
        value_parts(&raw(value), &doubts, &raw("/home/u"))
            .iter()
            .map(|part| match part {
                ValuePart::Known(text) => text.to_string_lossy().into_owned(),
                ValuePart::Unknown { what, when_unset } => {
                    let what = match what {
                        Unknown::FromLogin(name) => format!("login {}", name.to_string_lossy()),
                        Unknown::Unseen(name) => format!("unseen {}", name.to_string_lossy()),
                        Unknown::Runtime(_) => "runtime".to_string(),
                    };
                    match when_unset {
                        None => format!("<{what}>"),
                        Some(WhenUnset::Text(text)) => {
                            format!("<{what} or {}>", text.to_string_lossy())
                        }
                        Some(other) => format!("<{what} {other:?}>"),
                    }
                }
            })
            .collect()
    }

    #[test]
    fn a_reference_is_a_part_in_its_place() {
        let path = [Unknown::FromLogin(raw("PATH"))];
        assert_eq!(
            parts("/home/u/bin:$PATH", &path),
            "/home/u/bin:<login PATH>"
        );
        assert_eq!(parts("${PATH}:/snap/bin", &path), "<login PATH>:/snap/bin");
        // Another name that starts the same isn't it.
        assert_eq!(parts("$PATHS:$PATH", &path), "$PATHS:<login PATH>");
        assert_eq!(parts("${PATHS}", &path), "${PATHS}");
    }

    #[test]
    fn a_default_is_said_with_home_filled_in() {
        let unseen = |name| [Unknown::Unseen(raw(name))];
        assert_eq!(
            parts(
                "${XDG_CACHE_HOME:-$HOME/.cache}/tool",
                &unseen("XDG_CACHE_HOME")
            ),
            "<unseen XDG_CACHE_HOME or /home/u/.cache>/tool"
        );
        assert_eq!(
            parts("${A-${HOME}x}", &unseen("A")),
            "<unseen A or /home/ux>"
        );
        // Still needs the shell: not shown half worked out.
        assert_eq!(
            parts("${A:-$HOMES}", &unseen("A")),
            "<unseen A SomethingElse>"
        );
        assert_eq!(
            parts("${A:-$(id)}", &unseen("A")),
            "<unseen A SomethingElse>"
        );
        assert_eq!(parts("${A:-}", &unseen("A")), "<unseen A>");
        // at-spi's file: the word is there only when the name is set.
        assert_eq!(
            parts("${GTK_MODULES:+$GTK_MODULES:}gail", &unseen("GTK_MODULES")),
            "<unseen GTK_MODULES Nothing>gail"
        );
    }

    #[test]
    fn a_command_is_one_part_whatever_is_in_it() {
        let unknown = [
            Unknown::Unseen(raw("A")),
            Unknown::Runtime(raw("$(echo $A)")),
        ];
        assert_eq!(parts("$(echo $A):$A", &unknown), "<runtime>:<unseen A>");
        assert_eq!(parts("$(echo $A)", &unknown), "<runtime>");
    }

    #[test]
    fn a_known_value_is_one_part_and_an_empty_one_none() {
        assert_eq!(parts("a $PATH", &[]), "a $PATH");
        assert_eq!(parts("", &[]), "");
    }
}
