//! The views: what each screen shows, as data (spec §4, the boundary). Everything the app
//! knows is worked out here, in Rust; a front end only presents a view and sends back
//! requests (refresh, reveal a name). A view is a Rust type and, the same thing, JSON
//! (`serde`), so a front end in any language, or a script, can read it.
//!
//! Each fact travels with its words (`Worded`), so the wording stays in the words crate.
//! Values that may be secret aren't in a view at all unless asked for by name (`Reveal`).

pub mod files;
pub mod flat;
pub mod how_to;
pub mod not_supported;

use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

use serde::{Deserialize, Serialize};

use enviromentat_core::RawText;
use enviromentat_core::lists::{self, Duplicate, OnDisk};
use enviromentat_core::masking;
use enviromentat_core::model::{
    Doubt, Effect, Host, Layer, Location, Origin, Provenance, Role, Unknown, Var,
};
use enviromentat_core::parts::{self, ValuePart};
use enviromentat_core::path_folders;
use enviromentat_core::problems::{self, Grade, Problem};
use enviromentat_core::server::ServerName;
use enviromentat_words as words;

/// The views' JSON format. Adding a field keeps it; removing, renaming or changing the
/// meaning of one raises it. A front end refuses a number it doesn't know.
pub const FORMAT: u32 = 1;

/// A fact and its sentence: the fact for front ends and scripts to act on, the words for
/// people.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worded<T> {
    pub fact: T,
    pub words: String,
}

/// The host of a view that came from `server`.
fn ssh_host(server: &ServerName) -> Host {
    Host::Ssh {
        alias_or_host: server.as_str().to_string(),
    }
}

/// Which values that may be secret a view may hold (spec §11: masked until revealed).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Reveal {
    /// None of them: each shows as masked.
    #[default]
    None,
    /// These names only.
    Names(Vec<RawText>),
    /// All of them (the CLI's `--reveal`).
    All,
}

impl Reveal {
    /// Whether the value of `name` may be shown.
    fn shows(&self, name: &RawText) -> bool {
        match self {
            Reveal::None => false,
            Reveal::Names(names) => names.contains(name),
            Reveal::All => true,
        }
    }
}

/// A value as a view holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Value {
    /// The value whole; `shown`, the line's own form with long `$(…)` shortened (spec §5);
    /// and `parts`, what is known and what isn't, in order, the unknown in words (spec §10,
    /// Values in words). None is escaped: what's safe depends on where it goes, so that's
    /// the front end's.
    Set {
        value: RawText,
        shown: String,
        parts: Vec<Part>,
    },
    /// The line removes the setting.
    Unset,
    /// May be a secret and wasn't asked for: the value isn't here.
    Masked,
}

/// A piece of a value: text a program gets as it is, or a part that isn't known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    Known(RawText),
    Unknown(Worded<Unknown>),
}

/// `value`'s parts, the unknown ones worded. The words keep full paths: they stand in a
/// value, which shows exactly what programs get.
fn parts_of(value: &RawText, doubts: &[Doubt], home: &Path) -> Vec<Part> {
    let home = RawText::from(home.as_os_str().as_bytes());
    parts::value_parts(value, doubts, &home)
        .into_iter()
        .map(|part| match part {
            ValuePart::Known(text) => Part::Known(text),
            ValuePart::Unknown { what, when_unset } => Part::Unknown(Worded {
                words: words::unknown_part(&what, when_unset.as_ref()),
                fact: what,
            }),
        })
        .collect()
}

/// Words that name places, with the account's home folder written `~` (spec §10).
fn tilde(words: String, home: &Path) -> String {
    words::with_tilde(&words, &home.to_string_lossy())
}

/// A place, as "~/.profile:9".
fn place(location: &Location, home: &Path) -> Worded<Location> {
    Worded {
        fact: location.clone(),
        words: tilde(words::place(location), home),
    }
}

/// Where a value comes from: a line in a file, or the login itself (spec §10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetBy {
    Line(Location),
    /// Set by the login, before the first startup file is read.
    Login,
}

/// Where `layer` is set; `None` when not known.
fn set_by(layer: &Layer, home: &Path) -> Option<Worded<SetBy>> {
    if layer.origin == Origin::Login {
        return Some(Worded {
            fact: SetBy::Login,
            words: words::label("place-login"),
        });
    }
    let at = layer.location.as_ref()?;
    Some(Worded {
        fact: SetBy::Line(at.clone()),
        words: place(at, home).words,
    })
}

/// What a view says about one layer: its value (or the mask), and why it may be wrong.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setting {
    pub value: Value,
    /// May hold a secret: masked unless revealed (even when revealed, a front end may
    /// offer to hide it again).
    pub sensitive: bool,
    /// Why the value may be wrong, each reason with its words; empty when it's exact.
    pub doubts: Vec<Worded<Doubt>>,
    /// All the reasons as one sentence ("may not run: …; partly known: …"), or `None`
    /// when the value is exact.
    pub doubts_words: Option<String>,
}

impl Setting {
    /// `layer` of `var`, as a view shows it. `file` is the layer's own file, so the
    /// reasons can say "line 12" for lines in it.
    fn of(var: &Var, layer: &Layer, file: &RawText, reveal: &Reveal, home: &Path) -> Self {
        let value = match &layer.value {
            None => Value::Unset,
            Some(_) if var.sensitive && !reveal.shows(&var.name) => Value::Masked,
            Some(value) => Value::Set {
                value: value.clone(),
                shown: words::shown_value(value, &layer.doubts),
                parts: parts_of(value, &layer.doubts, home),
            },
        };
        let known = match value {
            Value::Masked => masking::hidden_doubts(&layer.doubts),
            _ => layer.doubts.clone(),
        };
        let doubts_words = (!known.is_empty()).then(|| tilde(words::doubts(&known, file), home));
        let doubts = known
            .into_iter()
            .map(|doubt| Worded {
                words: tilde(words::doubt(&doubt, file), home),
                fact: doubt,
            })
            .collect();
        Setting {
            value,
            sensitive: var.sensitive,
            doubts,
            doubts_words,
        }
    }
}

/// What a layer does to the value before it (spec §10). No text here: it could be a
/// secret, and the words leave a hidden one out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Does {
    Sets,
    Unsets,
    Adds,
    /// Refers to the value and adds nothing (`PATH="$PATH"`).
    Nothing,
}

/// What `layer` of `var` does. `hidden`: the value may be a secret and wasn't asked for.
fn does(var: &Var, layer: &Layer, hidden: bool, home: &Path) -> Worded<Does> {
    let label = |fact, id| Worded {
        fact,
        words: words::label(id),
    };
    let Some(value) = &layer.value else {
        return label(Does::Unsets, "does-unsets");
    };
    // A piece of the value as the table shows it, a part that isn't known as `‹…›`.
    let in_words = |text: &RawText| -> String {
        parts_of(text, &layer.doubts, home)
            .iter()
            .map(|part| match part {
                Part::Known(text) => text.to_string_lossy().into_owned(),
                Part::Unknown(unknown) => format!("‹{}›", unknown.words),
            })
            .collect()
    };
    match &layer.effect {
        Effect::Replaces if hidden => label(Does::Sets, "does-sets-hidden"),
        Effect::Replaces if layer.origin == Origin::Login && layer.has_doubts() => {
            label(Does::Sets, "does-login-unknown")
        }
        Effect::Replaces => Worded {
            fact: Does::Sets,
            words: words::does_set(&in_words(value)),
        },
        Effect::Adds { before, after } if before.is_empty() && after.is_empty() => {
            label(Does::Nothing, "does-nothing")
        }
        Effect::Adds { .. } if hidden => label(Does::Adds, "does-adds-hidden"),
        Effect::Adds { before, after } => {
            let partly_known = layer
                .doubts
                .iter()
                .any(|doubt| matches!(doubt, Doubt::PartlyKnown(_)));
            // A list's entries one by one, each a place, so with `~`; other text as it is.
            let pieces = |text: &RawText, in_front: bool| -> Vec<String> {
                if text.is_empty() {
                    return Vec::new();
                }
                match lists::added(&var.name, text, in_front, partly_known) {
                    Some(entries) => entries
                        .iter()
                        .map(|entry| {
                            let entry = tilde(in_words(entry), home);
                            words::visible(&RawText::from(entry.as_str()))
                        })
                        .collect(),
                    None => vec![in_words(text)],
                }
            };
            Worded {
                fact: Does::Adds,
                words: words::does_add(&pieces(before, true), &pieces(after, false)),
            }
        }
    }
}

/// One layer of a variable's stack (spec §10): the login, or a line that sets it, in
/// reading order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackLayer {
    /// The file and line, or the login; `None` when not known (a front end says "source
    /// unknown").
    pub at: Option<Worded<SetBy>>,
    /// The `. file` lines that led to that file, outermost first (spec §7.2).
    pub via: Vec<Worded<Location>>,
    /// The whole value so far (masked as the row's is), and why it may be wrong.
    pub setting: Setting,
    /// What it does: "adds `~/bin` in front". Says a hidden value is hidden.
    pub does: Worded<Does>,
    /// Its part in the result: decides the value, is replaced, is kept, or isn't read.
    pub role: Worded<Role>,
    /// How sure it is, when not seen in a running program (spec §10: shown for every
    /// layer that isn't `Observed`).
    pub provenance: Option<Worded<Provenance>>,
}

/// Every layer of `var`, in reading order.
fn stack_of(var: &Var, reveal: &Reveal, home: &Path) -> Vec<StackLayer> {
    var.layers
        .iter()
        .enumerate()
        .map(|(index, layer)| {
            let role = var.role(index);
            let replaced_by = var.replaced_by(index).and_then(|by| by.location.as_ref());
            let hidden = var.sensitive && !reveal.shows(&var.name);
            StackLayer {
                at: set_by(layer, home),
                via: layer.via.iter().map(|at| place(at, home)).collect(),
                setting: Setting::of(var, layer, &file_of(layer.location.as_ref()), reveal, home),
                does: does(var, layer, hidden, home),
                role: Worded {
                    words: tilde(
                        words::role(&role, layer.location.as_ref(), replaced_by),
                        home,
                    ),
                    fact: role,
                },
                provenance: (layer.provenance != Provenance::Observed).then(|| Worded {
                    fact: layer.provenance,
                    words: words::provenance(layer.provenance),
                }),
            }
        })
        .collect()
}

/// One entry of a list-valued variable, for the tree (spec §10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListEntry {
    /// As it is in the value: a folder, or a part not known (`$PATH`) as written.
    pub text: RawText,
    /// How to show it: spaces and tabs at either end made visible (`␣/opt/bin`), a long
    /// `$(…)` shortened.
    pub shown: String,
    /// The layer whose line added it, as a place in the stack (spec §5): the tree links
    /// it there.
    pub layer: usize,
    /// That line, when it has one.
    pub added_by: Option<Worded<Location>>,
    /// Added in the window (spec §10, Your `PATH` folders): the app may change it.
    pub added_here: bool,
    /// What is at its path: a folder (✓) or not (✗). `None` for an entry where looking
    /// means nothing: empty, relative (its problem says why), or known only when the files
    /// run.
    pub on_disk: Option<Worded<OnDisk>>,
    /// Known only when the files run (`$PATH` from the login), and why: no ✓/✗, never a
    /// duplicate.
    pub unknown: Option<String>,
    /// In the list more than once: every copy says so, and whether it counts.
    pub duplicate: Option<Worded<Duplicate>>,
}

/// The entries of `var`, when it's a list with a value the view may show. `on_disk` looks
/// up what is at a path (the collector's, so the view never reads the disk itself).
fn list_entries(
    var: &Var,
    reveal: &Reveal,
    home: &Path,
    on_disk: &dyn Fn(&RawText) -> OnDisk,
) -> Option<Vec<ListEntry>> {
    if var.sensitive && !reveal.shows(&var.name) {
        return None;
    }
    let entries = lists::entries(var)?;
    let duplicates = lists::duplicates(var, &entries, home.as_os_str().as_bytes());
    let list = entries
        .iter()
        .map(|entry| {
            let layer = &var.layers[entry.added_by];
            let looked = !entry.unknown && entry.text.as_bytes().starts_with(b"/");
            ListEntry {
                shown: if entry.unknown {
                    words::runtime_part(&entry.text)
                } else {
                    words::visible(&entry.text)
                },
                layer: entry.added_by,
                added_by: layer.location.as_ref().map(|at| place(at, home)),
                added_here: layer
                    .location
                    .as_ref()
                    .is_some_and(|at| path_folders::is_file(&at.file, home.as_os_str().as_bytes())),
                on_disk: looked.then(|| {
                    let found = on_disk(&entry.text);
                    Worded {
                        words: words::on_disk(&found),
                        fact: found,
                    }
                }),
                unknown: entry
                    .unknown
                    .then(|| words::unknown(&unknown_part(layer, &entry.text))),
                duplicate: duplicates
                    .iter()
                    .find(|(text, _)| !entry.unknown && *text == entry.text)
                    .map(|(_, duplicate)| Worded {
                        fact: duplicate.clone(),
                        words: tilde(words::duplicate(duplicate), home),
                    }),
                text: entry.text.clone(),
            }
        })
        .collect();
    Some(list)
}

/// Which of `layer`'s unknown parts an unknown entry is, matched by how it's written
/// (`$PATH`, `${PATH}`); one not found is taken as known only when it runs.
fn unknown_part(layer: &Layer, text: &RawText) -> Unknown {
    let written = |name: &RawText| {
        let name = name.to_string_lossy();
        [format!("${name}"), format!("${{{name}}}")]
            .iter()
            .any(|form| form.as_bytes() == text.as_bytes())
    };
    layer
        .doubts
        .iter()
        .filter_map(|doubt| match doubt {
            Doubt::PartlyKnown(parts) => Some(parts),
            _ => None,
        })
        .flatten()
        .find(|part| match part {
            Unknown::FromLogin(name) | Unknown::Unseen(name) => written(name),
            Unknown::Runtime(source) => source == text,
        })
        .cloned()
        .unwrap_or_else(|| Unknown::Runtime(text.clone()))
}

/// A problem with the setup (spec §10): the fact, what it means in words, its grade, and
/// every place involved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemEntry {
    pub fact: Problem,
    pub words: String,
    pub grade: Worded<Grade>,
    pub at: Vec<Worded<Location>>,
    /// After a refresh, whether it was there at the last capture.
    pub since: Option<Worded<Since>>,
}

/// How a problem compares with the last capture (spec §10, Refresh).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Since {
    New,
    Still,
}

/// The problems of `vars`, the variables one context gets: likely mistakes first.
/// `home`: the account's home folder, for list duplicates from the system's own files.
fn problems_of(vars: &[Var], home: &Path) -> Vec<ProblemEntry> {
    let mut found = problems::name_problems(vars);
    found.extend(problems::order_problems(vars));
    found.extend(lists::list_problems(vars, home.as_os_str().as_bytes()));
    found.extend(problems::not_read_problems(vars));
    // A stable sort: within a grade, the order `name_problems` gives.
    found.sort_by_key(|problem| problem.kind.grade());
    found
        .into_iter()
        .map(|problem| {
            let grade = problem.kind.grade();
            ProblemEntry {
                words: tilde(words::problem(&problem.kind), home),
                grade: Worded {
                    fact: grade,
                    words: words::grade(grade),
                },
                at: problem.at.iter().map(|at| place(at, home)).collect(),
                since: None,
                fact: problem,
            }
        })
        .collect()
}

/// The file of a layer, or nothing when it has none (inherited, source unknown).
fn file_of(location: Option<&Location>) -> RawText {
    location
        .map(|location| location.file.clone())
        .unwrap_or_default()
}
