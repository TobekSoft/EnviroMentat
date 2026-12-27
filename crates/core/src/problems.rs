//! Problems with the setup (spec §10): things that depart from convention or work only by
//! luck, whatever the app knows. Doubts (spec §5) are about what the app can't know.
//!
//! The name problems (M4) follow POSIX Base Definitions §8.1: the standard tools' names are
//! upper-case letters, digits and `_`; case is never folded; lower-case names are for
//! applications; other bytes are tolerated.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::RawText;
use crate::model::{Doubt, Location, SkipReason, Var};
use crate::startup::word::is_name;

/// One problem, with every place involved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub kind: ProblemKind,
    /// Every file and line involved, when known.
    pub at: Vec<Location>,
}

/// What is wrong. A fact with its data; the front ends word it (spec §5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProblemKind {
    /// A name that looks like a system name but isn't it (`Path`, or `PАTH` with a
    /// Cyrillic `А`): whatever set it probably meant `meant`.
    TwinOfSystemName {
        name: RawText,
        meant: RawText,
        how: Twin,
    },
    /// `http_proxy` and `HTTP_PROXY` (or another pair) both set, to different values:
    /// programs differ in which they read, so they go through different proxies.
    ProxyPairDisagrees { lower: RawText, upper: RawText },
    /// Outside POSIX's portable form: bash can't set or use it, `environment.d` refuses it.
    NotPortableName { name: RawText },
    /// Names equal ignoring case, none a system name (often a habit from Windows).
    DiffersOnlyInCase { names: Vec<RawText> },
    /// `/etc/profile.d` files that set `name` to different values, in an order that
    /// depends on the language setting: users with different languages get different
    /// values (spec §7.1). The files in reading order.
    OrderByLanguage { name: RawText, files: Vec<RawText> },
    /// A list value with an empty entry where it counts (spec §10's table): a `:` at
    /// either end, or `::`.
    EmptyListEntry { name: RawText },
    /// A list entry not starting with `/`: relative to the current folder.
    RelativeListEntry { name: RawText, entry: RawText },
    /// A list entry with a space or tab at either end: a different folder.
    SpacesInListEntry { name: RawText, entry: RawText },
    /// The same entry twice in a list, counted (spec §10: the user's to fix, and sure).
    DuplicateListEntry { name: RawText, entry: RawText },
    /// A startup file that sets things, which this context passes over because
    /// `read_instead` comes first (`~/.profile` when `~/.bash_profile` exists, spec §7.1).
    /// `names`: what it sets, in the order first seen, so their rows are marked.
    StartupFileNotRead {
        file: RawText,
        read_instead: RawText,
        names: Vec<RawText>,
    },
}

/// How a twin differs from the system name it looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Twin {
    /// Only in upper and lower case (`Path`).
    Case,
    /// A letter from another alphabet that looks the same (`PАTH`).
    Lookalike,
}

/// How seriously to take a problem, from what the convention says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Grade {
    LikelyMistake,
    WorthALook,
}

impl ProblemKind {
    pub fn grade(&self) -> Grade {
        match self {
            ProblemKind::TwinOfSystemName { .. }
            | ProblemKind::ProxyPairDisagrees { .. }
            | ProblemKind::OrderByLanguage { .. }
            | ProblemKind::EmptyListEntry { .. }
            | ProblemKind::RelativeListEntry { .. }
            | ProblemKind::SpacesInListEntry { .. } => Grade::LikelyMistake,
            ProblemKind::NotPortableName { .. }
            | ProblemKind::DiffersOnlyInCase { .. }
            | ProblemKind::DuplicateListEntry { .. }
            | ProblemKind::StartupFileNotRead { .. } => Grade::WorthALook,
        }
    }

    /// The names involved, so a front end can mark their rows.
    pub fn names(&self) -> Vec<&RawText> {
        match self {
            ProblemKind::TwinOfSystemName { name, .. }
            | ProblemKind::NotPortableName { name }
            | ProblemKind::OrderByLanguage { name, .. }
            | ProblemKind::EmptyListEntry { name }
            | ProblemKind::RelativeListEntry { name, .. }
            | ProblemKind::SpacesInListEntry { name, .. }
            | ProblemKind::DuplicateListEntry { name, .. } => vec![name],
            ProblemKind::ProxyPairDisagrees { lower, upper } => vec![lower, upper],
            ProblemKind::DiffersOnlyInCase { names }
            | ProblemKind::StartupFileNotRead { names, .. } => names.iter().collect(),
        }
    }
}

/// The names the system and the standard tools use (spec §10): the login's, POSIX §8's
/// and the XDG base folders. Grown when a case is seen.
const SYSTEM_NAMES: &[&str] = &[
    // Set by the login (spec §7.2).
    "HOME",
    "LOGNAME",
    "MAIL",
    "PATH",
    "SHELL",
    "USER",
    // POSIX Base Definitions §8.2 and §8.3.
    "LANG",
    "LC_ALL",
    "LC_COLLATE",
    "LC_CTYPE",
    "LC_MESSAGES",
    "LC_MONETARY",
    "LC_NUMERIC",
    "LC_TIME",
    "TERM",
    "TMPDIR",
    "TZ",
    // The XDG Base Directory specification.
    "XDG_CACHE_HOME",
    "XDG_CONFIG_DIRS",
    "XDG_CONFIG_HOME",
    "XDG_DATA_DIRS",
    "XDG_DATA_HOME",
    "XDG_RUNTIME_DIR",
    "XDG_STATE_HOME",
];

/// The proxy settings used in both cases; each pair is compared, never counted as a
/// difference in case alone.
const PROXY_NAMES: &[&str] = &[
    "http_proxy",
    "https_proxy",
    "ftp_proxy",
    "no_proxy",
    "all_proxy",
];

/// The problems with the names of `vars`, the variables one context gets. Only names
/// with a value count: one a context unsets is not something it has.
pub fn name_problems(vars: &[Var]) -> Vec<Problem> {
    let present: Vec<&Var> = vars.iter().filter(|var| var.resolved().is_some()).collect();
    let mut problems = Vec::new();

    for var in &present {
        let name = var.name.as_bytes();
        if let Some((meant, how)) = twin_of_system_name(name) {
            problems.push(Problem {
                kind: ProblemKind::TwinOfSystemName {
                    name: var.name.clone(),
                    meant: RawText::from(meant),
                    how,
                },
                at: where_set(&[var]),
            });
        } else if !is_name(name) {
            // A lookalike twin is not portable either; it's said once, as the twin.
            problems.push(Problem {
                kind: ProblemKind::NotPortableName {
                    name: var.name.clone(),
                },
                at: where_set(&[var]),
            });
        }
    }

    // Names equal ignoring case, grouped by their lower-case form. A `BTreeMap` keeps
    // the groups in order, so the problems come out the same every time.
    let mut by_folded: BTreeMap<Vec<u8>, Vec<&Var>> = BTreeMap::new();
    for var in &present {
        by_folded
            .entry(var.name.as_bytes().to_ascii_lowercase())
            .or_default()
            .push(var);
    }
    for (folded, group) in by_folded {
        if group.len() < 2 {
            continue;
        }
        if PROXY_NAMES.iter().any(|proxy| proxy.as_bytes() == folded) {
            proxy_pair(&group, &mut problems);
            continue;
        }
        // A group holding a system name is twins of it, said above.
        let has_system_name = group.iter().any(|var| {
            SYSTEM_NAMES
                .iter()
                .any(|s| s.as_bytes() == var.name.as_bytes())
        });
        if has_system_name {
            continue;
        }
        let mut names: Vec<RawText> = group.iter().map(|var| var.name.clone()).collect();
        names.sort();
        problems.push(Problem {
            kind: ProblemKind::DiffersOnlyInCase { names },
            at: where_set(&group),
        });
    }
    problems
}

/// A proxy pair (`http_proxy`, `HTTP_PROXY`) whose values differ. Other spellings of
/// the same name (`Http_Proxy`) are left alone: both usual forms are in normal use.
fn proxy_pair(group: &[&Var], problems: &mut Vec<Problem>) {
    let lower = group
        .iter()
        .find(|var| var.name.as_bytes() == var.name.as_bytes().to_ascii_lowercase());
    let upper = group
        .iter()
        .find(|var| var.name.as_bytes() == var.name.as_bytes().to_ascii_uppercase());
    if let (Some(lower), Some(upper)) = (lower, upper)
        && lower.resolved() != upper.resolved()
    {
        problems.push(Problem {
            kind: ProblemKind::ProxyPairDisagrees {
                lower: lower.name.clone(),
                upper: upper.name.clone(),
            },
            at: where_set(&[lower, upper]),
        });
    }
}

/// The system name `name` looks like but isn't, and how: the same ignoring ASCII case,
/// or the same length with every ASCII letter matching and the others from another
/// alphabet (no Unicode tables needed: a lookalike is whatever isn't ASCII in a place
/// where the system name has a letter).
fn twin_of_system_name(name: &[u8]) -> Option<(&'static str, Twin)> {
    for system in SYSTEM_NAMES {
        let system_bytes = system.as_bytes();
        if name == system_bytes {
            return None;
        }
        if name.eq_ignore_ascii_case(system_bytes) {
            return Some((system, Twin::Case));
        }
    }
    // Lookalikes: compared character by character. Bytes that aren't UTF-8 can't be
    // judged, so they never count as a lookalike.
    let text = std::str::from_utf8(name).ok()?;
    let chars: Vec<char> = text.chars().collect();
    let foreign = chars.iter().filter(|c| !c.is_ascii()).count();
    if foreign == 0 || foreign * 2 >= chars.len() {
        return None;
    }
    SYSTEM_NAMES.iter().find_map(|system| {
        let same_shape = system.len() == chars.len()
            && system.chars().zip(&chars).all(|(s, c)| {
                if c.is_ascii() {
                    s.eq_ignore_ascii_case(c)
                } else {
                    s.is_ascii_alphabetic()
                }
            });
        same_shape.then_some((*system, Twin::Lookalike))
    })
}

/// Where each of `vars` gets its value: the deciding layer's file and line.
/// The variables whose value depends on the language setting, from their layers'
/// `OrderByLanguage` doubts (spec §7.1): one problem each, at every line involved.
pub fn order_problems(vars: &[Var]) -> Vec<Problem> {
    vars.iter()
        .filter_map(|var| {
            let mut files = None;
            let mut at = Vec::new();
            for layer in &var.layers {
                for doubt in &layer.doubts {
                    if let Doubt::OrderByLanguage(involved) = doubt {
                        files.get_or_insert_with(|| involved.clone());
                        at.extend(layer.location.clone());
                    }
                }
            }
            Some(Problem {
                kind: ProblemKind::OrderByLanguage {
                    name: var.name.clone(),
                    files: files?,
                },
                at,
            })
        })
        .collect()
}

/// The startup files that set things but aren't read, because bash reads only the first
/// of several that exists (spec §7.1, §10): one problem each, in the order first seen, at
/// every line of theirs that sets something. A file read by such a file counts as part of
/// it: its layers carry the reading file first in `via`.
pub fn not_read_problems(vars: &[Var]) -> Vec<Problem> {
    let mut problems: Vec<Problem> = Vec::new();
    for var in vars {
        for layer in &var.layers {
            let Some(SkipReason::NotFirstExisting {
                read_instead,
                among,
            }) = &layer.skipped
            else {
                continue;
            };
            let Some(top) = layer.via.first().or(layer.location.as_ref()) else {
                continue;
            };
            // Named as the list of files names it (`~/.profile`, like `read_instead`),
            // when it is one of them; the places keep the real path.
            let file = among
                .iter()
                .find(|listed| {
                    let tail = listed
                        .as_bytes()
                        .strip_prefix(b"~")
                        .unwrap_or(listed.as_bytes());
                    top.file.as_bytes().ends_with(tail)
                })
                .unwrap_or(&top.file);
            let found = problems.iter_mut().find(|problem| {
                matches!(&problem.kind, ProblemKind::StartupFileNotRead { file: seen, .. } if seen == file)
            });
            let problem = match found {
                Some(problem) => problem,
                None => {
                    problems.push(Problem {
                        kind: ProblemKind::StartupFileNotRead {
                            file: file.clone(),
                            read_instead: read_instead.clone(),
                            names: Vec::new(),
                        },
                        at: Vec::new(),
                    });
                    // Just pushed, so there is a last one.
                    problems.last_mut().expect("just pushed")
                }
            };
            if let ProblemKind::StartupFileNotRead { names, .. } = &mut problem.kind
                && !names.contains(&var.name)
            {
                names.push(var.name.clone());
            }
            if let Some(location) = &layer.location
                && !problem.at.contains(location)
            {
                problem.at.push(location.clone());
            }
        }
    }
    problems
}

fn where_set(vars: &[&Var]) -> Vec<Location> {
    vars.iter()
        .filter_map(|var| var.winner()?.location.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Layer, Origin, Provenance};

    fn var(name: &[u8], value: Option<&str>, line: u32) -> Var {
        Var::new(
            RawText::from(name),
            vec![Layer {
                origin: Origin::Profile,
                location: Some(Location {
                    file: RawText::from("~/.profile"),
                    line: Some(line),
                }),
                via: Vec::new(),
                value: value.map(RawText::from),
                provenance: Provenance::Parsed,
                doubts: vec![],
                skipped: None,
                effect: crate::model::Effect::Replaces,
            }],
        )
    }

    fn kinds(vars: &[Var]) -> Vec<ProblemKind> {
        name_problems(vars).into_iter().map(|p| p.kind).collect()
    }

    fn twin(name: &str, meant: &str, how: Twin) -> ProblemKind {
        ProblemKind::TwinOfSystemName {
            name: RawText::from(name),
            meant: RawText::from(meant),
            how,
        }
    }

    #[test]
    fn ordinary_names_have_no_problems() {
        let vars = [
            var(b"PATH", Some("/usr/bin"), 1),
            var(b"EDITOR", Some("vim"), 2),
            var(b"my_app_setting", Some("1"), 3),
        ];
        assert_eq!(kinds(&vars), []);
    }

    #[test]
    fn a_case_twin_of_a_system_name() {
        let vars = [
            var(b"PATH", Some("/usr/bin"), 1),
            var(b"Path", Some("/opt"), 9),
        ];
        let problems = name_problems(&vars);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].kind, twin("Path", "PATH", Twin::Case));
        assert_eq!(problems[0].kind.grade(), Grade::LikelyMistake);
        assert_eq!(problems[0].at[0].line, Some(9));
    }

    #[test]
    fn a_twin_alone_still_counts() {
        // `Path` without `PATH`: still probably meant `PATH`.
        assert_eq!(
            kinds(&[var(b"tz", Some("UTC"), 1)]),
            [twin("tz", "TZ", Twin::Case)]
        );
    }

    #[test]
    fn a_lookalike_letter() {
        // `PАTH` with a Cyrillic capital A (bytes D0 90).
        let name = "P\u{0410}TH";
        assert_eq!(
            kinds(&[var(name.as_bytes(), Some("/x"), 1)]),
            [twin(name, "PATH", Twin::Lookalike)]
        );
    }

    #[test]
    fn mostly_foreign_names_are_not_lookalikes() {
        // Two of four letters foreign: a name in another script, not a lookalike. Not
        // portable, though.
        let name = "P\u{0410}\u{0422}H";
        assert_eq!(
            kinds(&[var(name.as_bytes(), Some("/x"), 1)]),
            [ProblemKind::NotPortableName {
                name: RawText::from(name)
            }]
        );
    }

    #[test]
    fn names_bash_cannot_use() {
        let vars = [
            var(b"MY-SETTING", Some("1"), 1),
            var(b"2FAST", Some("1"), 2),
            var(b"BAD\xff", Some("1"), 3),
        ];
        let names: Vec<RawText> = kinds(&vars)
            .into_iter()
            .map(|kind| match kind {
                ProblemKind::NotPortableName { name } => name,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(names.len(), 3);
        assert_eq!(
            ProblemKind::NotPortableName {
                name: names[0].clone()
            }
            .grade(),
            Grade::WorthALook
        );
    }

    #[test]
    fn names_that_differ_only_in_case() {
        let vars = [
            var(b"MY_TOOL", Some("1"), 1),
            var(b"my_tool", Some("2"), 2),
            var(b"OTHER", Some("1"), 3),
        ];
        assert_eq!(
            kinds(&vars),
            [ProblemKind::DiffersOnlyInCase {
                names: vec![RawText::from("MY_TOOL"), RawText::from("my_tool")]
            }]
        );
    }

    #[test]
    fn proxy_pairs_are_compared_not_counted_as_case() {
        let agree = [
            var(b"http_proxy", Some("http://p:3128"), 1),
            var(b"HTTP_PROXY", Some("http://p:3128"), 2),
        ];
        assert_eq!(kinds(&agree), []);
        let disagree = [
            var(b"https_proxy", Some("http://a:3128"), 1),
            var(b"HTTPS_PROXY", Some("http://b:3128"), 2),
        ];
        let problems = name_problems(&disagree);
        assert_eq!(
            problems[0].kind,
            ProblemKind::ProxyPairDisagrees {
                lower: RawText::from("https_proxy"),
                upper: RawText::from("HTTPS_PROXY"),
            }
        );
        assert_eq!(problems[0].at.len(), 2);
    }

    #[test]
    fn unset_names_are_not_there() {
        assert_eq!(kinds(&[var(b"Path", None, 1)]), []);
    }

    #[test]
    fn names_lists_the_rows_involved() {
        let kind = ProblemKind::ProxyPairDisagrees {
            lower: RawText::from("no_proxy"),
            upper: RawText::from("NO_PROXY"),
        };
        assert_eq!(kind.names().len(), 2);
    }

    #[test]
    fn a_startup_file_passed_over_is_worth_a_look_at_each_line_it_sets() {
        let skipped = |name: &str, line: u32| {
            let mut var = var(name.as_bytes(), Some("/x"), line);
            var.layers[0].skipped = Some(SkipReason::NotFirstExisting {
                read_instead: RawText::from("~/.bash_profile"),
                among: vec![
                    RawText::from("~/.bash_profile"),
                    RawText::from("~/.profile"),
                ],
            });
            var
        };
        let vars = [
            skipped("PATH", 3),
            skipped("EDITOR", 5),
            var(b"LANG", Some("C"), 1),
        ];
        let problems = not_read_problems(&vars);
        let at = |line| Location {
            file: RawText::from("~/.profile"),
            line: Some(line),
        };
        assert_eq!(
            problems,
            [Problem {
                kind: ProblemKind::StartupFileNotRead {
                    file: RawText::from("~/.profile"),
                    read_instead: RawText::from("~/.bash_profile"),
                    names: vec![RawText::from("PATH"), RawText::from("EDITOR")],
                },
                at: vec![at(3), at(5)],
            }]
        );
        assert_eq!(problems[0].kind.grade(), Grade::WorthALook);
        assert_eq!(problems[0].kind.names().len(), 2);
    }

    #[test]
    fn a_value_that_depends_on_the_language_is_a_likely_mistake() {
        use crate::startup::shell;
        use crate::startup::stack::{Shell, StartupFile, assemble};
        let profile_d = |name: &str, text: &str| {
            let path = format!("/etc/profile.d/{name}");
            let parsed = shell::parse(text.as_bytes());
            let mut file = StartupFile::new(Origin::Profile, RawText::from(path.as_str()), parsed);
            file.by_language = true;
            file
        };
        let files = [
            profile_d("B.sh", "export EDITOR=vim\n"),
            profile_d("a-b.sh", "export EDITOR=nano\n"),
        ];
        let vars = assemble(&files, &[], Shell::Interactive);
        let problems = order_problems(&vars);
        let at = |name: &str| Location {
            file: RawText::from(format!("/etc/profile.d/{name}").as_str()),
            line: Some(1),
        };
        assert_eq!(
            problems,
            [Problem {
                kind: ProblemKind::OrderByLanguage {
                    name: RawText::from("EDITOR"),
                    files: vec![at("B.sh").file, at("a-b.sh").file],
                },
                at: vec![at("B.sh"), at("a-b.sh")],
            }]
        );
        assert_eq!(problems[0].kind.grade(), Grade::LikelyMistake);
    }
}
