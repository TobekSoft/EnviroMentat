//! systemd's `environment.d` format (`*.conf` files, and `/etc/environment` when linked
//! in), as tested 2026-12-11 by running systemd 255's generator on sample files
//! (spec §7.2).
//!
//! `NAME=value` per line; `#` lines are comments; quotes are removed and `\` escapes the
//! next character; then `$` references expand, even ones that were inside single
//! quotes, and even `\$`. `export NAME=value` is refused. A `#` after the value is part
//! of it.

use super::word::{self, Part, Word};
use super::{Parsed, Statement, ignored, logical_lines, trim_end, trim_start};
use crate::model::{Consequence, LineProblem};

pub fn parse(text: &[u8]) -> Parsed {
    let mut parsed = Parsed::default();
    for (line, content) in logical_lines(text) {
        let content = trim_start(&content);
        if content.is_empty() || content.starts_with(b"#") {
            continue;
        }
        let Some(equals) = content.iter().position(|&byte| byte == b'=') else {
            parsed.notes.push(ignored(
                line,
                LineProblem::NoEquals,
                Consequence::IgnoredBySystemd,
            ));
            continue;
        };
        let name = trim_end(&content[..equals]);
        if !word::is_name(name) {
            let problem = if name.starts_with(b"export ") {
                LineProblem::ExportNotAllowed
            } else {
                LineProblem::InvalidName
            };
            parsed
                .notes
                .push(ignored(line, problem, Consequence::IgnoredBySystemd));
            continue;
        }
        let Some(unquoted) = unquote(&content[equals + 1..]) else {
            parsed.notes.push(ignored(
                line,
                LineProblem::UnclosedQuote,
                Consequence::LeftOut,
            ));
            continue;
        };
        parsed.statements.push(Statement::Assign {
            name: name.to_vec(),
            value: references(&unquoted),
            line,
            exported: true,
            may_not_run: None,
        });
    }
    parsed
}

/// Removes quotes and escapes, as systemd does before expanding. `None` if a quote is
/// never closed. Spaces around an unquoted value are dropped.
fn unquote(raw: &[u8]) -> Option<Vec<u8>> {
    #[derive(PartialEq)]
    enum State {
        Plain,
        Single,
        Double,
    }
    let raw = trim_start(raw);
    let mut out = Vec::new();
    // Where the value's last character that isn't unquoted space ends, so trailing
    // unquoted spaces can be cut off at the end.
    let mut keep = 0;
    let mut state = State::Plain;
    let mut bytes = raw.iter().copied();
    while let Some(byte) = bytes.next() {
        match (&state, byte) {
            (State::Plain, b'\'') => state = State::Single,
            (State::Plain, b'"') => state = State::Double,
            (State::Single, b'\'') | (State::Double, b'"') => state = State::Plain,
            (State::Plain | State::Double, b'\\') => {
                // A `\` at the very end escapes nothing and is dropped.
                out.extend(bytes.next());
            }
            (_, byte) => out.push(byte),
        }
        if state != State::Plain || !matches!(byte, b' ' | b'\t') {
            keep = out.len();
        }
    }
    if state != State::Plain {
        return None;
    }
    out.truncate(keep);
    Some(out)
}

/// Splits already-unquoted text into literal text and `$` references.
fn references(text: &[u8]) -> Word {
    let mut parts = Vec::new();
    let mut literal = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let (part, used) = match rest {
            [b'$', b'{', after @ ..] => match word::closing_brace(after) {
                Some(close) => {
                    let source = &rest[..close + 3];
                    let part = word::parse_braced(&after[..close], source, &references);
                    (Some(part), source.len())
                }
                None => (None, 1),
            },
            [b'$', after @ ..] if word::name_len(after) > 0 => {
                let len = word::name_len(after);
                let part = Part::Param {
                    name: after[..len].to_vec(),
                    op: word::ParamOp::Plain,
                    source: rest[..len + 1].to_vec(),
                };
                (Some(part), len + 1)
            }
            _ => (None, 1),
        };
        match part {
            Some(part) => {
                if !literal.is_empty() {
                    // `mem::take` moves the collected text out and leaves an empty Vec.
                    parts.push(Part::Literal(std::mem::take(&mut literal)));
                }
                parts.push(part);
            }
            None => literal.push(text[i]),
        }
        i += used;
    }
    if !literal.is_empty() {
        parts.push(Part::Literal(literal));
    }
    Word(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Each assignment as (line, name, expanded value), expanding with `known`.
    fn values(text: &str, known: &[(&str, &str)]) -> Vec<(u32, String, String)> {
        let map: HashMap<Vec<u8>, Vec<u8>> = known
            .iter()
            .map(|(n, v)| (n.as_bytes().to_vec(), v.as_bytes().to_vec()))
            .collect();
        parse(text.as_bytes())
            .statements
            .iter()
            .map(|statement| match statement {
                Statement::Assign {
                    name, value, line, ..
                } => {
                    let value = value.expand(&|n| map.get(n).cloned()).value;
                    (
                        *line,
                        String::from_utf8(name.clone()).unwrap(),
                        String::from_utf8(value).unwrap(),
                    )
                }
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    }

    fn one(text: &str, known: &[(&str, &str)]) -> String {
        let all = values(text, known);
        assert_eq!(all.len(), 1, "{all:?}");
        all[0].2.clone()
    }

    /// The results systemd 255's generator gave for the same lines (2026-12-11).
    #[test]
    fn matches_what_systemd_did() {
        assert_eq!(one("A=a b", &[]), "a b");
        assert_eq!(one("A=\"quoted value\"", &[]), "quoted value");
        assert_eq!(one("A='single $X'", &[("X", "")]), "single ");
        assert_eq!(one("A=$B/x:${B}", &[("B", "base")]), "base/x:base");
        assert_eq!(one("A=${U:-fallback}", &[("U", "")]), "fallback");
        assert_eq!(one("A=${B:+alt}", &[("B", "base")]), "alt");
        assert_eq!(one("A=a\\$b", &[("b", "")]), "a");
        assert_eq!(one("  A=1", &[]), "1");
        assert_eq!(one("A=x # comment?", &[]), "x # comment?");
        assert_eq!(
            one("A=$HOME", &[("HOME", "/fixture/home")]),
            "/fixture/home"
        );
    }

    #[test]
    fn export_is_refused_with_a_note() {
        let parsed = parse(b"export A=1\n");
        assert!(parsed.statements.is_empty());
        assert_eq!(
            parsed.notes,
            [ignored(
                1,
                LineProblem::ExportNotAllowed,
                Consequence::IgnoredBySystemd
            )]
        );
    }

    #[test]
    fn comments_blanks_and_bad_lines() {
        let parsed = parse(b"# comment\n\n  # indented\nnot a setting\n1A=x\nOK=1\n");
        assert_eq!(parsed.statements.len(), 1);
        assert_eq!(
            parsed.notes,
            [
                ignored(4, LineProblem::NoEquals, Consequence::IgnoredBySystemd),
                ignored(5, LineProblem::InvalidName, Consequence::IgnoredBySystemd),
            ]
        );
    }

    #[test]
    fn an_unclosed_quote_leaves_the_line_out() {
        let parsed = parse(b"A=\"never closed\nB=2\n");
        assert_eq!(parsed.statements.len(), 1);
        assert_eq!(
            parsed.notes,
            [ignored(1, LineProblem::UnclosedQuote, Consequence::LeftOut)]
        );
    }

    #[test]
    fn unknown_references_stay_and_line_numbers_are_kept() {
        assert_eq!(
            values("# c\nPATH=/opt/foo/bin:$PATH\n", &[]),
            [(2, "PATH".into(), "/opt/foo/bin:$PATH".into())]
        );
    }

    #[test]
    fn quoted_spaces_are_kept_unquoted_ones_trimmed() {
        assert_eq!(one("A=  x  ", &[]), "x");
        assert_eq!(one("A=\" x \"", &[]), " x ");
    }

    #[test]
    fn values_are_estimated_only_with_references() {
        let parsed = parse(b"A=plain\nB=$A\n");
        let estimated: Vec<bool> = parsed
            .statements
            .iter()
            .map(|s| match s {
                Statement::Assign { value, .. } => value.expand(&|_| None).estimated(),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(estimated, [false, true]);
    }
}
