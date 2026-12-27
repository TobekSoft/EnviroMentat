//! List-valued variables (spec §5, §10): which variables are lists, each entry with the
//! line that added it, and the problems lists can have.
//!
//! Which names are lists, and what an empty entry means in each, comes from each one's
//! documentation (spec §10's table). A name not listed is never split.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::RawText;
use crate::model::{Doubt, Location, OsError, Var};
use crate::problems::{Problem, ProblemKind};

/// How one list-valued variable reads its entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListKind {
    /// The bytes that separate entries: `:`, and for `LD_LIBRARY_PATH` also `;`.
    pub separators: &'static [u8],
    /// Whether an empty entry is a problem, and where.
    pub empty: Empty,
    /// Whether an entry not starting with `/` is a problem.
    pub relative_counts: bool,
    /// An empty or relative entry lets whatever is in the user's current folder in:
    /// the problem's words say so.
    pub security: bool,
    /// What a line that adds a folder does when the list isn't set yet.
    pub if_unset: IfUnset,
}

/// What a line that adds a folder to a list has to do when the list isn't set yet, so that
/// it leaves no empty entry where one does harm (spec §10, `how-to add`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IfUnset {
    /// Nothing special: the login always sets it (`PATH`), or an empty entry is meant.
    KeepsEmptyEntry,
    /// Adds the folder alone (`LD_LIBRARY_PATH`).
    FolderAlone,
    /// Adds the folder to the default ones, which no longer apply once the list is set.
    Defaults(&'static str),
}

/// When an empty entry is a problem (spec §10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Empty {
    /// Anywhere.
    Counts,
    /// Never: it means something on purpose (`MANPATH`'s default, `CDPATH`'s current
    /// folder).
    Meant,
    /// Except as the last entry, where it means the default folders (`INFOPATH`).
    CountsUnlessLast,
}

/// The list kind of `name`, if it is one of the list-valued variables (spec §10).
pub fn kind(name: &[u8]) -> Option<ListKind> {
    let colon: &'static [u8] = b":";
    let kind = |empty, relative_counts, security| ListKind {
        separators: colon,
        empty,
        relative_counts,
        security,
        if_unset: IfUnset::KeepsEmptyEntry,
    };
    Some(match name {
        b"PATH" => kind(Empty::Counts, true, true),
        b"LD_LIBRARY_PATH" => ListKind {
            separators: b":;",
            if_unset: IfUnset::FolderAlone,
            ..kind(Empty::Counts, true, true)
        },
        b"CDPATH" => kind(Empty::Meant, false, false),
        b"MANPATH" => kind(Empty::Meant, true, false),
        b"INFOPATH" => kind(Empty::CountsUnlessLast, true, false),
        b"XDG_DATA_DIRS" => ListKind {
            if_unset: IfUnset::Defaults("/usr/local/share:/usr/share"),
            ..kind(Empty::Counts, true, false)
        },
        b"XDG_CONFIG_DIRS" => ListKind {
            if_unset: IfUnset::Defaults("/etc/xdg"),
            ..kind(Empty::Counts, true, false)
        },
        _ => return None,
    })
}

/// One entry of a list value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// As it is in the value: a folder, or a part not known (`$PATH`) as written.
    pub text: RawText,
    /// The layer whose line added it, as a place in the variable's `layers`.
    pub added_by: usize,
    /// A part only known when the files run (`$PATH` from the login): no ✓/✗, never a
    /// duplicate.
    pub unknown: bool,
}

/// The entries of `var`'s value, each with the layer that added it (spec §5): the layers
/// that apply are walked in reading order, each one's entries compared in order with the
/// ones before, as a diff compares lines. `None` if `var` isn't a list or has no value.
pub fn entries(var: &Var) -> Option<Vec<Entry>> {
    let kind = kind(var.name.as_bytes())?;
    // Each entry so far, with the layer that added it.
    let mut current: Vec<(Vec<u8>, usize)> = Vec::new();
    let mut partly_known = false;
    for (index, layer) in var.layers.iter().enumerate() {
        if layer.skipped.is_some() {
            continue;
        }
        let Some(value) = &layer.value else {
            // Unset: the list starts again.
            current.clear();
            continue;
        };
        partly_known = layer
            .doubts
            .iter()
            .any(|doubt| matches!(doubt, Doubt::PartlyKnown(_)));
        let new = split(value.as_bytes(), kind.separators, partly_known);
        current = carry(&current, new, index);
    }
    // An unset winner: no value, so no list.
    var.resolved()?;
    Some(
        current
            .into_iter()
            .map(|(text, added_by)| Entry {
                unknown: partly_known && holds_a_reference(&text),
                text: RawText::from(text),
                added_by,
            })
            .collect(),
    )
}

/// The entries a line adds to the list `name`, from the text it puts in front of the
/// earlier value (`in_front`) or behind it, the separator that joins the two left out
/// (`/opt/bin:` in front adds `/opt/bin`). `None` when `name` isn't a list, or the text
/// runs straight into the value with no separator, so it isn't entries of its own.
pub fn added(
    name: &RawText,
    text: &RawText,
    in_front: bool,
    partly_known: bool,
) -> Option<Vec<RawText>> {
    let kind = kind(name.as_bytes())?;
    let mut entries = split(text.as_bytes(), kind.separators, partly_known);
    // The joining separator leaves an empty piece on the value's side.
    let joint = if in_front {
        entries.pop()?
    } else {
        entries.remove(0)
    };
    (joint.is_empty() && !entries.is_empty())
        .then(|| entries.into_iter().map(RawText::from).collect())
}

/// `value` split at `separators`. When the value is partly known, a reference left as
/// written (`${XDG_DATA_DIRS:-/usr/share}`, `$(…)`) is one entry, whatever is inside it.
fn split(value: &[u8], separators: &[u8], partly_known: bool) -> Vec<Vec<u8>> {
    let mut entries = vec![Vec::new()];
    let mut i = 0;
    while i < value.len() {
        let byte = value[i];
        if partly_known && byte == b'$' && matches!(value.get(i + 1), Some(b'{' | b'(')) {
            // Up to the matching close, nested ones skipped.
            let (open, close) = if value[i + 1] == b'{' {
                (b'{', b'}')
            } else {
                (b'(', b')')
            };
            let mut depth = 0usize;
            let mut end = value.len();
            for (j, &b) in value.iter().enumerate().skip(i + 1) {
                if b == open {
                    depth += 1;
                } else if b == close {
                    depth -= 1;
                    if depth == 0 {
                        end = j + 1;
                        break;
                    }
                }
            }
            if let Some(last) = entries.last_mut() {
                last.extend_from_slice(&value[i..end]);
            }
            i = end;
            continue;
        }
        if separators.contains(&byte) {
            entries.push(Vec::new());
        } else if let Some(last) = entries.last_mut() {
            last.push(byte);
        }
        i += 1;
    }
    entries
}

/// Whether an entry holds a reference left as written (`$PATH`, `${X:-y}`, `$(…)`).
fn holds_a_reference(text: &[u8]) -> bool {
    text.windows(2).any(|pair| {
        pair[0] == b'$'
            && (pair[1] == b'{'
                || pair[1] == b'('
                || pair[1] == b'_'
                || pair[1].is_ascii_alphabetic())
    })
}

/// The entries of `new`, each keeping the layer that added it in `before` when the two
/// lists' longest common run in order pairs it with one there; the others are added by
/// `layer`.
fn carry(before: &[(Vec<u8>, usize)], new: Vec<Vec<u8>>, layer: usize) -> Vec<(Vec<u8>, usize)> {
    // `common[i][j]`: the longest common run in order of `before[i..]` and `new[j..]`.
    let (n, m) = (before.len(), new.len());
    let mut common = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            common[i][j] = if before[i].0 == new[j] {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }
    let mut result = Vec::with_capacity(m);
    let (mut i, mut j) = (0, 0);
    while j < m {
        if i < n && before[i].0 == new[j] {
            result.push((new[j].clone(), before[i].1));
            i += 1;
            j += 1;
        } else if i < n && common[i + 1][j] >= common[i][j + 1] {
            i += 1;
        } else {
            result.push((new[j].clone(), layer));
            j += 1;
        }
    }
    result
}

/// What is at an entry's path, for the tree's ✓/✗ (spec §10). Found by the collector,
/// which can look at the files; core only carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnDisk {
    /// A folder, or a link to one: ✓.
    Folder,
    /// Something that isn't a folder (a file): ✗.
    NotAFolder,
    /// Nothing there: ✗. Common and harmless (`~/bin` before it's made), never a problem.
    Missing,
    /// The system wouldn't say (a folder on the way not readable): neither ✓ nor ✗.
    CouldNotLook(OsError),
}

/// What the tree says about an entry that is in the list more than once (spec §10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Duplicate {
    /// Counted as a problem: the user's to fix, and sure to happen.
    Counted,
    /// A line that added a copy may not run: "twice if `at` runs". Not counted.
    IfRuns(Location),
    /// Every copy comes from files outside the account's home folder: harmless, not
    /// counted.
    FromTheSystem,
}

/// Each entry `var` has more than once (unknown and empty ones aside), first copy first,
/// with what the tree says about it. `home`: the account's home folder.
pub fn duplicates(var: &Var, entries: &[Entry], home: &[u8]) -> Vec<(RawText, Duplicate)> {
    // A `BTreeMap` of text to copies, then sorted by first place, so the order is stable.
    let mut copies: BTreeMap<&RawText, Vec<&Entry>> = BTreeMap::new();
    for entry in entries {
        if !entry.unknown && !entry.text.as_bytes().is_empty() {
            copies.entry(&entry.text).or_default().push(entry);
        }
    }
    let mut found: Vec<(usize, RawText, Duplicate)> = copies
        .into_iter()
        .filter(|(_, copies)| copies.len() > 1)
        .map(|(text, copies)| {
            let first = entries
                .iter()
                .position(|entry| &entry.text == text)
                .unwrap_or(0);
            let layers: Vec<_> = copies
                .iter()
                .map(|entry| &var.layers[entry.added_by])
                .collect();
            // The line to name: one that may not run. Best a `. file` line that read a
            // copy's file (byobu's branch), over a copy's own `if` (`~/.profile`'s
            // `if [ -d "$HOME/bin" ]`), which runs whenever the folder is there.
            let read_by = layers.iter().find_map(|layer| {
                layer.doubts.iter().find_map(|doubt| match doubt {
                    Doubt::ReadConditionally { at, .. } => Some(at.clone()),
                    _ => None,
                })
            });
            let own = || {
                layers.iter().find_map(|layer| {
                    let doubt = layer.doubts.iter().any(|doubt| {
                        matches!(doubt, Doubt::MayNotRun(_) | Doubt::AfterReturn { .. })
                    });
                    doubt.then(|| layer.location.clone()).flatten()
                })
            };
            let may_not_run = read_by.or_else(own);
            let in_home = |layer: &&crate::model::Layer| {
                layer.location.as_ref().is_some_and(|location| {
                    let file = location.file.as_bytes();
                    file.starts_with(home) && file.get(home.len()) == Some(&b'/')
                })
            };
            let duplicate = match may_not_run {
                Some(at) => Duplicate::IfRuns(at),
                None if !layers.iter().any(in_home) => Duplicate::FromTheSystem,
                None => Duplicate::Counted,
            };
            (first, text.clone(), duplicate)
        })
        .collect();
    found.sort_by_key(|(first, _, _)| *first);
    found
        .into_iter()
        .map(|(_, text, duplicate)| (text, duplicate))
        .collect()
}

/// The problems with the list values of `vars` (spec §10): empty, relative and
/// space-padded entries where they count, and duplicates counted. `home`: the account's
/// home folder, for duplicates from the system's own files. A variable that may be
/// secret is passed over: its problems would name parts of a masked value (spec §11).
pub fn list_problems(vars: &[Var], home: &[u8]) -> Vec<Problem> {
    let mut problems = Vec::new();
    for var in vars.iter().filter(|var| !var.sensitive) {
        let (Some(kind), Some(entries)) = (kind(var.name.as_bytes()), entries(var)) else {
            continue;
        };
        let at = |entry: &Entry| var.layers[entry.added_by].location.clone();
        let name = || var.name.clone();

        let last = entries.len().saturating_sub(1);
        let empty: Vec<Location> = entries
            .iter()
            .enumerate()
            .filter(|(index, entry)| {
                entry.text.as_bytes().is_empty()
                    && match kind.empty {
                        Empty::Counts => true,
                        Empty::Meant => false,
                        Empty::CountsUnlessLast => *index != last,
                    }
            })
            .filter_map(|(_, entry)| at(entry))
            .collect();
        if !empty.is_empty() {
            problems.push(Problem {
                kind: ProblemKind::EmptyListEntry { name: name() },
                at: dedup(empty),
            });
        }

        for entry in entries.iter().filter(|entry| !entry.unknown) {
            let text = entry.text.as_bytes();
            let (Some(first), Some(last)) = (text.first(), text.last()) else {
                continue;
            };
            let kind = if [first, last].iter().any(|b| matches!(b, b' ' | b'\t')) {
                ProblemKind::SpacesInListEntry {
                    name: name(),
                    entry: entry.text.clone(),
                }
            } else if kind.relative_counts && *first != b'/' {
                ProblemKind::RelativeListEntry {
                    name: name(),
                    entry: entry.text.clone(),
                }
            } else {
                continue;
            };
            problems.push(Problem {
                kind,
                at: at(entry).into_iter().collect(),
            });
        }

        for (text, duplicate) in duplicates(var, &entries, home) {
            if duplicate != Duplicate::Counted {
                continue;
            }
            let places = entries
                .iter()
                .filter(|entry| entry.text == text)
                .filter_map(at)
                .collect();
            problems.push(Problem {
                kind: ProblemKind::DuplicateListEntry {
                    name: name(),
                    entry: text,
                },
                at: dedup(places),
            });
        }
    }
    problems
}

/// `places` with repeats removed, the first of each kept.
fn dedup(places: Vec<Location>) -> Vec<Location> {
    let mut kept: Vec<Location> = Vec::new();
    for place in places {
        if !kept.contains(&place) {
            kept.push(place);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Condition, Layer, Origin, Provenance, Unknown};

    fn layer(file: &str, line: u32, value: Option<&str>, doubts: Vec<Doubt>) -> Layer {
        Layer {
            origin: Origin::Profile,
            location: Some(at(file, line)),
            via: Vec::new(),
            value: value.map(RawText::from),
            provenance: Provenance::Parsed,
            doubts,
            skipped: None,
            effect: crate::model::Effect::Replaces,
        }
    }

    fn at(file: &str, line: u32) -> Location {
        Location {
            file: RawText::from(file),
            line: Some(line),
        }
    }

    fn var(name: &str, layers: Vec<Layer>) -> Var {
        Var::new(RawText::from(name), layers)
    }

    /// Each entry as "text<-layer index", `?` after it when unknown.
    fn shown(var: &Var) -> Vec<String> {
        entries(var)
            .unwrap()
            .iter()
            .map(|entry| {
                format!(
                    "{}<-{}{}",
                    entry.text.to_string_lossy(),
                    entry.added_by,
                    if entry.unknown { "?" } else { "" }
                )
            })
            .collect()
    }

    fn from_login() -> Vec<Doubt> {
        vec![Doubt::PartlyKnown(vec![Unknown::FromLogin(RawText::from(
            "PATH",
        ))])]
    }

    #[test]
    fn only_the_documented_names_are_lists() {
        for name in [
            "PATH",
            "LD_LIBRARY_PATH",
            "CDPATH",
            "MANPATH",
            "INFOPATH",
            "XDG_DATA_DIRS",
            "XDG_CONFIG_DIRS",
        ] {
            assert!(kind(name.as_bytes()).is_some(), "{name}");
        }
        for name in [
            "PYTHONPATH",
            "PKG_CONFIG_PATH",
            "PERL5LIB",
            "Path",
            "EDITOR",
        ] {
            assert!(kind(name.as_bytes()).is_none(), "{name}");
        }
        let path = var(
            "EDITOR",
            vec![layer("/etc/profile", 1, Some("a:b"), vec![])],
        );
        assert_eq!(entries(&path), None);
    }

    #[test]
    fn each_entry_keeps_the_line_that_added_it() {
        let path = var(
            "PATH",
            vec![
                layer("/etc/environment", 1, Some("/usr/bin:/bin"), vec![]),
                layer(
                    "/etc/profile",
                    4,
                    Some("/usr/local/bin:/usr/bin:/bin"),
                    vec![],
                ),
                layer(
                    "/home/u/.profile",
                    2,
                    Some("/home/u/bin:/usr/local/bin:/usr/bin:/bin:/opt"),
                    vec![],
                ),
            ],
        );
        assert_eq!(
            shown(&path),
            [
                "/home/u/bin<-2",
                "/usr/local/bin<-1",
                "/usr/bin<-0",
                "/bin<-0",
                "/opt<-2"
            ]
        );
    }

    #[test]
    fn a_part_not_known_is_one_entry_and_never_a_duplicate() {
        let path = var(
            "XDG_DATA_DIRS",
            vec![layer(
                "/etc/profile.d/flatpak.sh",
                25,
                Some("$(…):${XDG_DATA_DIRS:-/usr/local/share:/usr/share}:/opt"),
                vec![Doubt::PartlyKnown(vec![Unknown::Unseen(RawText::from(
                    "XDG_DATA_DIRS",
                ))])],
            )],
        );
        assert_eq!(
            shown(&path),
            [
                "$(…)<-0?",
                "${XDG_DATA_DIRS:-/usr/local/share:/usr/share}<-0?",
                "/opt<-0"
            ]
        );
    }

    #[test]
    fn an_unset_starts_the_list_again_and_skipped_layers_dont_count() {
        let mut skipped = layer("/home/u/.profile", 1, Some("/skipped"), vec![]);
        skipped.skipped = Some(crate::model::SkipReason::TurnedOff);
        let path = var(
            "PATH",
            vec![
                layer("/etc/a", 1, Some("/a"), vec![]),
                layer("/etc/b", 1, None, vec![]),
                skipped,
                layer("/etc/c", 1, Some("/a:/c"), vec![]),
            ],
        );
        assert_eq!(shown(&path), ["/a<-3", "/c<-3"]);
    }

    /// Stock Ubuntu's shape (spec §10): one copy of `~/bin` from `~/.profile` read inside
    /// byobu's branch, which may not run; the other from `~/.profile` itself.
    #[test]
    fn a_duplicate_from_a_line_that_may_not_run_names_it_and_isnt_counted() {
        let byobu = vec![
            from_login()[0].clone(),
            Doubt::ReadConditionally {
                at: at("/etc/profile.d/Z97-byobu.sh", 27),
                condition: Condition::If,
            },
        ];
        let path = var(
            "PATH",
            vec![
                layer("/home/u/.profile", 21, Some("/home/u/bin:$PATH"), byobu),
                layer(
                    "/home/u/.profile",
                    21,
                    Some("/home/u/bin:/home/u/bin:$PATH"),
                    from_login(),
                ),
            ],
        );
        let entries = entries(&path).unwrap();
        assert_eq!(
            duplicates(&path, &entries, b"/home/u"),
            [(
                RawText::from("/home/u/bin"),
                Duplicate::IfRuns(at("/etc/profile.d/Z97-byobu.sh", 27))
            )]
        );
        assert_eq!(list_problems(&[path], b"/home/u"), []);
    }

    #[test]
    fn a_duplicate_from_the_systems_own_files_is_harmless() {
        let path = var(
            "PATH",
            vec![
                layer("/etc/environment", 1, Some("/usr/bin:/snap/bin"), vec![]),
                layer(
                    "/usr/lib/environment.d/990-snapd.conf",
                    2,
                    Some("/usr/bin:/snap/bin:/snap/bin"),
                    vec![],
                ),
            ],
        );
        let entries = entries(&path).unwrap();
        assert_eq!(
            duplicates(&path, &entries, b"/home/u"),
            [(RawText::from("/snap/bin"), Duplicate::FromTheSystem)]
        );
        assert_eq!(list_problems(&[path], b"/home/u"), []);
    }

    #[test]
    fn a_duplicate_the_users_files_cause_is_counted() {
        let path = var(
            "PATH",
            vec![
                layer("/etc/environment", 1, Some("/usr/bin"), vec![]),
                layer("/home/u/.profile", 9, Some("/usr/bin:/usr/bin"), vec![]),
            ],
        );
        assert_eq!(
            list_problems(&[path], b"/home/u"),
            [Problem {
                kind: ProblemKind::DuplicateListEntry {
                    name: RawText::from("PATH"),
                    entry: RawText::from("/usr/bin"),
                },
                at: vec![at("/etc/environment", 1), at("/home/u/.profile", 9)],
            }]
        );
    }

    fn problem_kinds(name: &str, value: &str) -> Vec<ProblemKind> {
        let v = var(
            name,
            vec![layer("/home/u/.profile", 1, Some(value), vec![])],
        );
        list_problems(&[v], b"/home/u")
            .into_iter()
            .map(|problem| problem.kind)
            .collect()
    }

    #[test]
    fn a_value_that_may_be_secret_is_passed_over() {
        let path = var(
            "PATH",
            vec![layer(
                "/home/u/.profile",
                1,
                Some("https://u:pw@host:bin"),
                vec![],
            )],
        );
        assert!(path.sensitive);
        assert_eq!(list_problems(&[path], b"/home/u"), []);
    }

    #[test]
    fn empty_relative_and_padded_entries_count_by_name() {
        let n = |s: &str| RawText::from(s);
        assert_eq!(
            problem_kinds("PATH", "/usr/bin::bin: /opt"),
            [
                ProblemKind::EmptyListEntry { name: n("PATH") },
                ProblemKind::RelativeListEntry {
                    name: n("PATH"),
                    entry: n("bin")
                },
                ProblemKind::SpacesInListEntry {
                    name: n("PATH"),
                    entry: n(" /opt")
                },
            ]
        );
        // MANPATH's empty entry puts the default in; CDPATH's `.` is normal.
        assert_eq!(problem_kinds("MANPATH", ":/opt/man"), []);
        assert_eq!(problem_kinds("CDPATH", ".:~:/usr:"), []);
        // INFOPATH: at the end it appends the default; elsewhere not documented.
        assert_eq!(problem_kinds("INFOPATH", "/opt/info:"), []);
        assert_eq!(
            problem_kinds("INFOPATH", ":/opt/info"),
            [ProblemKind::EmptyListEntry {
                name: n("INFOPATH")
            }]
        );
        // `;` separates LD_LIBRARY_PATH's entries too.
        assert_eq!(
            problem_kinds("LD_LIBRARY_PATH", "/opt/lib;lib"),
            [ProblemKind::RelativeListEntry {
                name: n("LD_LIBRARY_PATH"),
                entry: n("lib")
            }]
        );
    }

    #[test]
    fn added_entries_leave_out_the_separator_that_joins_them() {
        let added = |name: &str, text: &str, in_front| {
            added(&RawText::from(name), &RawText::from(text), in_front, true).map(|entries| {
                entries
                    .iter()
                    .map(|entry| entry.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
            })
        };
        let list = |entries: &[&str]| Some(entries.iter().map(|e| e.to_string()).collect());
        assert_eq!(added("PATH", "/a:/b:", true), list(&["/a", "/b"]));
        assert_eq!(added("PATH", ":/a", false), list(&["/a"]));
        // An empty entry is one too; a reference is one entry, whatever is inside it.
        assert_eq!(added("PATH", ":", false), list(&[""]));
        assert_eq!(added("PATH", "${X:-/a:/b}:", true), list(&["${X:-/a:/b}"]));
        // Glued to the value, or not a list: no entries.
        assert_eq!(added("PATH", "/a", true), None);
        assert_eq!(added("LESS", "-R:", true), None);
    }
}
