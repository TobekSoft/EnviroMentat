//! Turning a process environment into variables: from `/proc/<pid>/environ` bytes, or
//! from name–value pairs (spec §6, §7.1).
//!
//! Every variable gets one layer: inherited, observed. Where it was first set is for
//! later milestones (static layers, M3; trace, M10).

use std::collections::HashSet;

use crate::RawText;
use crate::model::{Effect, Layer, Note, Origin, Provenance, Var};

/// The variables found in one environment, and anything odd about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Environ {
    /// In the order found; one per name.
    pub vars: Vec<Var>,
    pub notes: Vec<Note>,
}

/// Parses `/proc/<pid>/environ`: `NAME=value` entries, each ended by a NUL byte.
///
/// The kernel doesn't enforce `NAME=value`, so an entry without `=` or with an empty
/// name is left out and counted in a note (never quoted: it could be a secret).
pub fn parse_environ(bytes: &[u8]) -> Environ {
    let mut pairs = Vec::new();
    let mut malformed = 0;
    // Split on NUL; the last entry ends with one too, which leaves an empty piece at the
    // end, so empty pieces are skipped.
    for entry in bytes.split(|&byte| byte == 0).filter(|e| !e.is_empty()) {
        match split_entry(entry) {
            Some(pair) => pairs.push(pair),
            None => malformed += 1,
        }
    }
    let mut environ = from_pairs(pairs);
    if malformed > 0 {
        environ.notes.push(Note::Malformed { count: malformed });
    }
    environ
}

/// Builds the variables from name–value pairs, as given by a running program's own
/// environment.
///
/// If a name appears more than once, the first is kept: that is the one `getenv`
/// returns, so the one most programs see. A note names the variable.
pub fn from_pairs(pairs: impl IntoIterator<Item = (RawText, RawText)>) -> Environ {
    let mut vars = Vec::new();
    let mut notes = Vec::new();
    // Names already taken. `HashSet<RawText>` works because `RawText` derives `Hash`
    // and `Eq`.
    let mut seen = HashSet::new();
    let mut reported = HashSet::new();
    for (name, value) in pairs {
        if !seen.insert(name.clone()) {
            // `insert` returns false when the name was already there.
            if reported.insert(name.clone()) {
                notes.push(Note::SetMoreThanOnce { name: name.clone() });
            }
            continue;
        }
        let layer = Layer {
            origin: Origin::ProcessInherited,
            location: None,
            via: Vec::new(),
            value: Some(value),
            provenance: Provenance::Observed,
            doubts: vec![],
            skipped: None,
            effect: Effect::Replaces,
        };
        vars.push(Var::new(name, vec![layer]));
    }
    Environ { vars, notes }
}

/// Splits `NAME=value` at the first `=` (values may contain more). `None` when there is
/// no `=` or the name is empty.
fn split_entry(entry: &[u8]) -> Option<(RawText, RawText)> {
    let equals = entry.iter().position(|&byte| byte == b'=')?;
    if equals == 0 {
        return None;
    }
    let (name, rest) = entry.split_at(equals);
    // `rest` starts with the `=` itself; the value is what follows it.
    Some((RawText::from(name), RawText::from(&rest[1..])))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (name, resolved value) for each variable, as text.
    fn pairs(environ: &Environ) -> Vec<(String, String)> {
        environ
            .vars
            .iter()
            .map(|var| {
                let value = var.resolved().map(|v| v.to_string_lossy().into_owned());
                (
                    var.name.to_string_lossy().into_owned(),
                    value.unwrap_or_default(),
                )
            })
            .collect()
    }

    #[test]
    fn parses_nul_separated_entries_in_order() {
        let environ = parse_environ(b"HOME=/home/u\0LANG=C\0PATH=/bin:/usr/bin\0");
        assert_eq!(
            pairs(&environ),
            [
                ("HOME".into(), "/home/u".into()),
                ("LANG".into(), "C".into()),
                ("PATH".into(), "/bin:/usr/bin".into()),
            ]
        );
        assert!(environ.notes.is_empty());
    }

    #[test]
    fn each_var_is_one_observed_inherited_layer() {
        let environ = parse_environ(b"A=1\0");
        let layers = &environ.vars[0].layers;
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].origin, Origin::ProcessInherited);
        assert_eq!(layers[0].provenance, Provenance::Observed);
        assert_eq!(layers[0].location, None);
    }

    #[test]
    fn values_keep_equals_signs_newlines_and_emptiness() {
        let environ = parse_environ(b"OPTS=a=b=c\0MULTI=one\ntwo\0EMPTY=\0");
        assert_eq!(
            pairs(&environ),
            [
                ("OPTS".into(), "a=b=c".into()),
                ("MULTI".into(), "one\ntwo".into()),
                ("EMPTY".into(), String::new()),
            ]
        );
        // Empty is a value, not unset.
        assert_eq!(environ.vars[2].resolved(), Some(&RawText::default()));
    }

    #[test]
    fn a_missing_final_nul_is_fine() {
        assert_eq!(pairs(&parse_environ(b"A=1\0B=2")).len(), 2);
    }

    #[test]
    fn empty_input_gives_nothing() {
        let environ = parse_environ(b"");
        assert!(environ.vars.is_empty());
        assert!(environ.notes.is_empty());
    }

    #[test]
    fn non_utf8_bytes_are_kept() {
        let environ = parse_environ(b"CAF\xc9=\xff\xfe\0");
        assert_eq!(environ.vars[0].name.as_bytes(), b"CAF\xc9");
        assert_eq!(
            environ.vars[0].resolved().map(RawText::as_bytes),
            Some(&b"\xff\xfe"[..])
        );
    }

    #[test]
    fn malformed_entries_are_counted_never_quoted() {
        let environ = parse_environ(b"A=1\0no-equals-secret\0=nameless\0B=2\0");
        assert_eq!(pairs(&environ).len(), 2);
        // A count only: no part of the bad entries (a secret, say) can get into it.
        assert_eq!(environ.notes, [Note::Malformed { count: 2 }]);
    }

    #[test]
    fn one_malformed_entry_reads_in_the_singular() {
        let environ = parse_environ(b"oops\0");
        assert_eq!(environ.notes, [Note::Malformed { count: 1 }]);
    }

    #[test]
    fn a_repeated_name_keeps_the_first_and_says_so_once() {
        let environ = parse_environ(b"X=first\0Y=1\0X=second\0X=third\0");
        assert_eq!(
            pairs(&environ),
            [("X".into(), "first".into()), ("Y".into(), "1".into())]
        );
        // The name only, never the values.
        assert_eq!(
            environ.notes,
            [Note::SetMoreThanOnce {
                name: RawText::from("X")
            }]
        );
    }

    #[test]
    fn from_pairs_marks_sensitive_names() {
        let environ = from_pairs([
            (RawText::from("API_TOKEN"), RawText::from("fixture")),
            (RawText::from("LANG"), RawText::from("C")),
        ]);
        assert!(environ.vars[0].sensitive);
        assert!(!environ.vars[1].sensitive);
    }
}
