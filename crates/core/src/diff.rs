//! Comparing two sets of variables (spec §6 compare mode, §10 refresh).
//!
//! Compares what each side *sees*: the resolved values. A variable whose winning layer
//! unsets it counts as absent, the same as one with no entry at all. Differences in
//! the layers alone (same value, set somewhere else) are not reported.

use std::collections::BTreeMap;

use crate::RawText;
use crate::model::Var;

/// One difference between side A and side B. For a refresh, A is the earlier capture
/// and B the new one.
//
// `'a` is a lifetime: each `&'a Var` borrows from the slices handed to [`diff`], so
// a `Change` can't outlive them. Borrowing means no variable is copied to compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change<'a> {
    OnlyInA(&'a Var),
    OnlyInB(&'a Var),
    Differs { a: &'a Var, b: &'a Var },
}

impl Change<'_> {
    /// The variable's name (the same on both sides).
    pub fn name(&self) -> &RawText {
        match self {
            Change::OnlyInA(var) | Change::OnlyInB(var) => &var.name,
            Change::Differs { a, .. } => &a.name,
        }
    }
}

/// The differences between `a` and `b`, sorted by name.
///
/// Names are expected to be unique on each side; if one appears twice, the later
/// entry is used.
pub fn diff<'a>(a: &'a [Var], b: &'a [Var]) -> Vec<Change<'a>> {
    let a = by_name(a);
    let b = by_name(b);

    // A BTreeMap keeps its keys sorted, so walking it gives the changes in name order.
    let mut changes = Vec::new();
    for (name, &var_a) in &a {
        match b.get(name) {
            None => changes.push(Change::OnlyInA(var_a)),
            Some(&var_b) if var_a.resolved() != var_b.resolved() => {
                changes.push(Change::Differs { a: var_a, b: var_b });
            }
            Some(_) => {}
        }
    }
    for (name, &var_b) in &b {
        if !a.contains_key(name) {
            changes.push(Change::OnlyInB(var_b));
        }
    }
    changes.sort_by(|x, y| x.name().cmp(y.name()));
    changes
}

/// The variables that resolve to a value, keyed by name.
fn by_name(vars: &[Var]) -> BTreeMap<&RawText, &Var> {
    vars.iter()
        .filter(|var| var.resolved().is_some())
        .map(|var| (&var.name, var))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Layer, Origin, Provenance};

    fn var(name: &str, value: Option<&str>) -> Var {
        Var::new(
            RawText::from(name),
            vec![Layer {
                origin: Origin::ProcessInherited,
                location: None,
                via: Vec::new(),
                value: value.map(RawText::from),
                provenance: Provenance::Observed,
                doubts: vec![],
                skipped: None,
                effect: crate::model::Effect::Replaces,
            }],
        )
    }

    /// Each change as (kind, name), easy to compare in an assertion.
    fn summary(changes: &[Change<'_>]) -> Vec<(&'static str, String)> {
        changes
            .iter()
            .map(|change| {
                let kind = match change {
                    Change::OnlyInA(_) => "only in A",
                    Change::OnlyInB(_) => "only in B",
                    Change::Differs { .. } => "differs",
                };
                (kind, change.name().to_string_lossy().into_owned())
            })
            .collect()
    }

    #[test]
    fn identical_sides_have_no_changes() {
        let side = [var("PATH", Some("/bin")), var("HOME", Some("/h"))];
        assert!(diff(&side, &side).is_empty());
    }

    #[test]
    fn reports_each_kind_of_change_sorted_by_name() {
        let terminal = [
            var("PATH", Some("/home/u/bin:/bin")),
            var("EDITOR", Some("vim")),
            var("LANG", Some("C")),
        ];
        let desktop = [
            var("LANG", Some("C")),
            var("PATH", Some("/bin")),
            var("DISPLAY", Some(":0")),
        ];
        assert_eq!(
            summary(&diff(&terminal, &desktop)),
            [
                ("only in B", "DISPLAY".to_string()),
                ("only in A", "EDITOR".to_string()),
                ("differs", "PATH".to_string()),
            ]
        );
    }

    #[test]
    fn differs_holds_both_sides() {
        let a = [var("PATH", Some("/a"))];
        let b = [var("PATH", Some("/b"))];
        let changes = diff(&a, &b);
        let [Change::Differs { a: var_a, b: var_b }] = changes.as_slice() else {
            panic!("expected one Differs, got {changes:?}");
        };
        assert_eq!(var_a.resolved(), Some(&RawText::from("/a")));
        assert_eq!(var_b.resolved(), Some(&RawText::from("/b")));
    }

    #[test]
    fn an_unset_variable_counts_as_absent() {
        let a = [var("PAGER", None), var("TERM", Some("xterm"))];
        let b = [var("PAGER", Some("less")), var("TERM", None)];
        assert_eq!(
            summary(&diff(&a, &b)),
            [
                ("only in B", "PAGER".to_string()),
                ("only in A", "TERM".to_string()),
            ]
        );
    }

    #[test]
    fn same_value_from_different_layers_is_not_a_change() {
        let a = [var("EDITOR", Some("vim"))];
        let mut b = [var("EDITOR", Some("vim"))];
        b[0].layers[0].origin = Origin::Profile;
        assert!(diff(&a, &b).is_empty());
    }

    #[test]
    fn an_empty_value_is_still_a_value() {
        let a = [var("EMPTY", Some(""))];
        let b: [Var; 0] = [];
        assert_eq!(summary(&diff(&a, &b)), [("only in A", "EMPTY".to_string())]);
    }

    #[test]
    fn non_utf8_values_are_compared_as_bytes() {
        let a = [Var::new(
            RawText::from("X"),
            vec![Layer {
                origin: Origin::ProcessInherited,
                location: None,
                via: Vec::new(),
                value: Some(RawText::from(&b"\xff"[..])),
                provenance: Provenance::Observed,
                doubts: vec![],
                skipped: None,
                effect: crate::model::Effect::Replaces,
            }],
        )];
        let mut b = a.clone();
        assert!(diff(&a, &b).is_empty());
        b[0].layers[0].value = Some(RawText::from(&b"\xfe"[..]));
        assert_eq!(summary(&diff(&a, &b)), [("differs", "X".to_string())]);
    }
}
