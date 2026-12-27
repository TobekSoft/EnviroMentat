//! Putting parsed startup files together into each variable's stack of layers (spec §5,
//! §7).
//!
//! Files are taken in the order a context reads them. Assignments fill in `$`
//! references from what came before; an assignment becomes a layer once it reaches
//! the environment (in shell files: once exported). A skipped file still shows its
//! layers, with the reason, but changes nothing for the files after it.
//!
//! A file read with `. file` comes in place, at that line, when the collector followed
//! it ([`StartupFile::sources`]): its layers carry the reading line in `via`, and that
//! line's doubts (spec §7.2).

use std::collections::{BTreeMap, HashMap, HashSet};

use super::order::could_sort_differently;
use super::word::{Expanded, Missing, ParamOp, Part, Word};
use super::{Branches, Parsed, Statement};
use crate::RawText;
use crate::lists::{self, OnDisk};
use crate::masking;
use crate::model::{
    Condition, Doubt, Effect, FileNote, Layer, LineNote, Location, NotChecked, Note, Origin,
    Provenance, SkipReason, Sourced, Unknown, Var, WhyNotChecked,
};

/// One startup file, parsed, in the place a context reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupFile {
    pub origin: Origin,
    /// The file's path on the system it was read from, e.g. `/etc/profile`.
    pub path: RawText,
    /// `Some(why)` if the context passes this file over, e.g. because
    /// `~/.bash_profile` exists.
    pub skipped: Option<SkipReason>,
    pub parsed: Parsed,
    /// Its place among its neighbours comes from a pattern bash sorts by the language
    /// setting (`/etc/profile.d/*.sh`, spec §7.1), not by bytes as the app does.
    pub by_language: bool,
    /// What became of its `. file` lines, in the order of their statements. A
    /// [`Statement::Source`] with no entry here (the `/etc/profile.d` loop, whose files
    /// are listed on their own) is passed over without a note.
    pub sources: Vec<Source>,
}

/// One `. file` line of a startup file, and what became of it (spec §7.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub line: u32,
    /// As written, to match it to its statement.
    pub written: Vec<u8>,
    /// The file's path when known (`/home/u/.bashrc`), else as written.
    pub path: RawText,
    pub outcome: Sourced,
    /// The file, read and parsed (its own `sources` filled in), when followed.
    pub file: Option<StartupFile>,
}

impl StartupFile {
    /// A file read directly, with nothing followed yet.
    pub fn new(origin: Origin, path: RawText, parsed: Parsed) -> Self {
        StartupFile {
            origin,
            path,
            skipped: None,
            parsed,
            by_language: false,
            sources: Vec::new(),
        }
    }

    /// Everything worth saying about the file: the parser's notes, and one for each
    /// `. file` line saying what became of it, in line order.
    pub fn notes(&self) -> Vec<FileNote> {
        let mut notes = self.parsed.notes.clone();
        notes.extend(self.sources.iter().map(|source| FileNote::Line {
            line: source.line,
            note: LineNote::ReadsAnotherFile {
                path: source.path.clone(),
                outcome: source.outcome,
            },
        }));
        // A stable sort: notes about the whole file (no line) stay first.
        notes.sort_by_key(|note| match note {
            FileNote::Line { line, .. } => *line,
            _ => 0,
        });
        notes
    }
}

/// Whether the shell reading the files is interactive: it decides the interactive
/// checks at the top of `~/.bashrc` (spec §7.2). A terminal's is (`bash -il`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    Interactive,
    NonInteractive,
}

/// What the shell knows about one variable while reading the files. `Clone`, so a chain
/// of branches can keep the state from before it; `PartialEq`, to see what a branch
/// changed.
#[derive(Clone, PartialEq)]
struct Known {
    /// `None` after `export NAME` for a name with no value yet, and for a name the
    /// login sets whose value isn't known (`PATH`).
    value: Option<Vec<u8>>,
    exported: bool,
    /// The doubts of the line that set it, carried to an `export` later.
    doubts: Vec<Doubt>,
    /// The line that set it; `None` for what was known before the first file.
    location: Option<Location>,
    /// How that line changed it: carried to an `export` later, which gives the layer.
    effect: Effect,
    /// After a chain whose branches set it differently without exporting it: what each
    /// of those branches left, in branch order, so an `export` shows every one (spec
    /// §7.2). Empty otherwise.
    branches: Vec<Known>,
    /// Another variable's hidden value is in this one (spec §11).
    holds_secret: bool,
}

/// `set -a`: whether plain assignments are exported (spec §7.2).
#[derive(Clone, Copy, PartialEq)]
enum ExportAll {
    Off,
    /// `Some(what it depends on)` when the `set -a` itself may not have run.
    On(Option<Condition>),
}

/// What `NAME=word` does to the value before it, its parts filled in by `lookup` (spec
/// §5): adds around it when the word uses `$NAME` once, as a plain `$NAME`; otherwise
/// replaces it (no `$NAME`, `$NAME` twice, or inside `${OTHER:-$NAME}`).
fn effect_of(name: &[u8], word: &Word, lookup: &dyn Fn(&[u8]) -> Option<Vec<u8>>) -> Effect {
    if word.uses(name) != 1 {
        return Effect::Replaces;
    }
    // The one use has to be a plain `$NAME`, not inside `${OTHER:-$NAME}`.
    let Some(at) = word.0.iter().position(
        |part| matches!(part, Part::Param { name: own, op: ParamOp::Plain, .. } if own == name),
    ) else {
        return Effect::Replaces;
    };
    let expand = |parts: &[Part]| RawText::from(Word(parts.to_vec()).expand(lookup).value);
    Effect::Adds {
        before: expand(&word.0[..at]),
        after: expand(&word.0[at + 1..]),
    }
}

/// Whether two lines give the same value in either order (spec §7.1): both add to the
/// value, the same in front (or one adding nothing there), and the same behind.
fn commute(a: &Effect, b: &Effect) -> bool {
    let agree = |x: &RawText, y: &RawText| x == y || x.is_empty() || y.is_empty();
    match (a, b) {
        (
            Effect::Adds { before, after },
            Effect::Adds {
                before: other_before,
                after: other_after,
            },
        ) => agree(before, other_before) && agree(after, other_after),
        _ => false,
    }
}

/// A chain of branches being read: the state before it, and what each finished
/// branch left.
struct Chain {
    before: HashMap<Vec<u8>, Known>,
    branches: Vec<HashMap<Vec<u8>, Known>>,
    /// The chain's folder or list check, when it was decided (spec §7.2).
    decided: Option<Decided>,
    /// The `else` branch is being read.
    in_else: bool,
}

/// A folder or list check, decided.
struct Decided {
    /// The first branch runs; otherwise the `else`, if any.
    first_runs: bool,
    /// Why the branch that doesn't run doesn't. `None` when there is no such branch: a list
    /// check whose lines run (it has no `else`).
    why_not: Option<SkipReason>,
    /// What the lines of the branch that runs depend on now: the block around the `if`.
    outer: Option<Condition>,
}

impl Chain {
    /// Why the branch being read doesn't run, when a check decided it.
    fn skip_reason(&self) -> Option<SkipReason> {
        let decided = self.decided.as_ref()?;
        let runs = decided.first_runs != self.in_else;
        if runs { None } else { decided.why_not.clone() }
    }
}

/// Looks at a path on the system the files come from: whether a folder is there (spec
/// §7.2, Folder checks). The collector's to give: core never looks itself.
pub type Folders<'a> = &'a dyn Fn(&RawText) -> OnDisk;

/// Names other sources in the same view set in the environment, each with the places
/// that set it (spec §7.2): a plain assignment to one of them may reach the environment,
/// since the name may have been exported already. A `BTreeMap`, so the order is stable.
pub type Elsewhere = BTreeMap<Vec<u8>, Vec<Location>>;

/// The names `vars` set in the environment, with every place that sets a value. Skipped
/// layers count too: a context that reads those files gets the name exported.
pub fn set_in_environment(vars: &[Var]) -> Elsewhere {
    vars.iter()
        .filter_map(|var| {
            let places: Vec<Location> = var
                .layers
                .iter()
                .filter(|layer| layer.value.is_some())
                .filter_map(|layer| layer.location.clone())
                .collect();
            (!places.is_empty()).then(|| (var.name.as_bytes().to_vec(), places))
        })
        .collect()
}

/// [`assemble_beside`] with no other sources, and nothing looked at: every folder check
/// stays a doubt (`MayNotRun`).
pub fn assemble(
    files: &[StartupFile],
    start: &[(RawText, Option<RawText>)],
    shell: Shell,
) -> Vec<Var> {
    assemble_beside(files, start, &Elsewhere::new(), shell, None)
}

/// Builds the variables the files set, in the order first seen, each with its layers in
/// reading order. `start` is what is in the environment before the first file: each name
/// with its value, or `None` when the value isn't known (e.g. the login's `PATH`). It
/// gives no layers of its own, but its names count as exported, so a plain
/// `PATH="$HOME/bin:$PATH"` reaches the environment, and its values fill in references.
/// A value filled in from `start` (the account's `HOME`) is exact: it adds no doubt.
/// `elsewhere`: names other sources set in the environment, so a plain assignment to one
/// is a layer that may not reach it (spec §7.2). `folders` decides the folder checks;
/// with `None`, every one stays a doubt.
pub fn assemble_beside(
    files: &[StartupFile],
    start: &[(RawText, Option<RawText>)],
    elsewhere: &Elsewhere,
    shell: Shell,
    folders: Option<Folders>,
) -> Vec<Var> {
    let known = start
        .iter()
        .map(|(name, value)| {
            let entry = Known {
                value: value.as_ref().map(|value| value.as_bytes().to_vec()),
                exported: true,
                doubts: Vec::new(),
                location: None,
                effect: Effect::Replaces,
                branches: Vec::new(),
                holds_secret: false,
            };
            (name.as_bytes().to_vec(), entry)
        })
        .collect();
    // The names the login sets: an unknown reference to one of these "comes from the
    // login"; any other unknown reference is set by no file read here.
    let from_login = start
        .iter()
        .map(|(name, _)| name.as_bytes().to_vec())
        .collect();
    let mut assembly = Assembly {
        shell,
        start,
        elsewhere,
        folders,
        known,
        from_login,
        unfollowed: Vec::new(),
        stacks: Stacks::default(),
        chains: Vec::new(),
        export_all: ExportAll::Off,
    };
    for file in files {
        assembly.file(file, &Reading::default());
    }
    let by_language: Vec<&RawText> = files
        .iter()
        .filter(|file| file.by_language)
        .map(|file| &file.path)
        .collect();
    assembly
        .stacks
        .into_vars()
        .into_iter()
        .map(|mut var| {
            mark_order_by_language(&mut var, &by_language);
            var
        })
        .collect()
}

/// `vars`, with what the login sets as the first layer of each name in `login`; a name no
/// file sets gets a variable of its own (spec §10). A value not known is a reference to the
/// name itself, `$PATH`, as a line that adds to it has it. Kept apart from
/// [`assemble_beside`], whose layers are lines in files, for the views that list those.
pub fn with_login(mut vars: Vec<Var>, login: &[(RawText, Option<RawText>)]) -> Vec<Var> {
    for (name, value) in login {
        let doubts = match value {
            Some(_) => Vec::new(),
            None => vec![Doubt::PartlyKnown(vec![Unknown::FromLogin(name.clone())])],
        };
        let value = value
            .clone()
            .unwrap_or_else(|| RawText::from([b"$", name.as_bytes()].concat()));
        let layer = Layer {
            origin: Origin::Login,
            location: None,
            via: Vec::new(),
            value: Some(value),
            provenance: Provenance::Parsed,
            doubts,
            skipped: None,
            effect: Effect::Replaces,
        };
        match vars.iter_mut().find(|var| var.name == *name) {
            Some(var) => var.layers.insert(0, layer),
            None => vars.push(Var::new(name.clone(), vec![layer])),
        }
    }
    vars
}

/// Gives `OrderByLanguage` to the layers of `var` from files in `by_language` whose two
/// orders could give different values, when their names could sort differently (spec
/// §7.1). Same values, or edits that commute (one adds before, the other after): the
/// order changes nothing.
fn mark_order_by_language(var: &mut Var, by_language: &[&RawText]) {
    // Each layer that applies, with the file of the pattern it belongs to: its own, or
    // for a line in a file read with `. file`, the outermost reading file.
    let in_pattern: Vec<(usize, RawText)> = var
        .layers
        .iter()
        .enumerate()
        .filter(|(_, layer)| layer.skipped.is_none())
        .filter_map(|(index, layer)| {
            let top = layer.via.first().or(layer.location.as_ref())?;
            by_language
                .contains(&&top.file)
                .then(|| (index, top.file.clone()))
        })
        .collect();
    let mut involved: Vec<RawText> = Vec::new();
    for (a, file_a) in &in_pattern {
        let clashes = in_pattern.iter().any(|(b, file_b)| {
            file_a != file_b
                && var.layers[*a].value != var.layers[*b].value
                && !commute(&var.layers[*a].effect, &var.layers[*b].effect)
                && could_sort_differently(file_name(file_a), file_name(file_b))
        });
        if clashes && !involved.contains(file_a) {
            involved.push(file_a.clone());
        }
    }
    if involved.is_empty() {
        return;
    }
    for (index, file) in &in_pattern {
        if involved.contains(file) {
            add(
                &mut var.layers[*index].doubts,
                Doubt::OrderByLanguage(involved.clone()),
            );
        }
    }
}

/// The last part of a path: `a.sh` of `/etc/profile.d/a.sh`.
fn file_name(path: &RawText) -> &[u8] {
    let bytes = path.as_bytes();
    // `rsplit` starts from the end, so its first piece is after the last `/`.
    bytes.rsplit(|&byte| byte == b'/').next().unwrap_or(bytes)
}

/// The state while reading the files, shared by every file, sourced ones included.
/// The reading state. `'a` is how long the borrowed `elsewhere` map lives: the
/// assembly only reads it, so it borrows rather than copies.
struct Assembly<'a> {
    shell: Shell,
    /// What is in the environment before the first file.
    start: &'a [(RawText, Option<RawText>)],
    elsewhere: &'a Elsewhere,
    folders: Option<Folders<'a>>,
    known: HashMap<Vec<u8>, Known>,
    from_login: HashSet<Vec<u8>>,
    /// The `. file`s not read so far (path not known, too deep, a loop, not readable):
    /// any of them may have changed what a later line uses.
    unfollowed: Vec<RawText>,
    stacks: Stacks,
    /// The chains of branches being read, innermost last (spec §7.2).
    chains: Vec<Chain>,
    /// Not kept per file: a file read with `. file` finds it as it is, and may change it.
    export_all: ExportAll,
}

/// How a file came to be read: what its reading line passes down to it.
#[derive(Default, Clone)]
struct Reading {
    /// The `. file` lines that led here, outermost first.
    via: Vec<Location>,
    /// Doubts every layer in the file gets: the reading lines' (spec §7.2).
    doubts: Vec<Doubt>,
    /// The reading file's skip reason: what a skipped file reads is skipped too.
    skipped: Option<SkipReason>,
}

impl Assembly<'_> {
    fn file(&mut self, file: &StartupFile, reading: &Reading) {
        let mut skipped = file.skipped.clone().or_else(|| reading.skipped.clone());
        // An `AfterReturn` for each `return` inside a block passed so far: later lines,
        // and the files read after it, run only if it didn't (spec §7.2).
        let mut after_return: Vec<Doubt> = Vec::new();
        // `peekable` lets the loop look at the next source without taking it.
        let mut sources = file.sources.iter().peekable();
        // Chains this file leaves open (a missing `fi`, a `return`) end with it.
        let chains_before = self.chains.len();

        for statement in &file.parsed.statements {
            // A branch a check decided against is skipped, with what it reads.
            let in_branch_not_run = self.chains.iter().find_map(Chain::skip_reason);
            let skipped_here = skipped.clone().or_else(|| in_branch_not_run.clone());
            let reads = skipped_here.is_none();
            // A line directly in a branch of an `if` that was decided depends only on
            // what is around the `if`: whether the branch runs is known, and a branch that
            // doesn't is skipped, not doubted. `Some(outer)` when the innermost chain this
            // file opened was decided.
            let decided_outer: Option<Option<Condition>> = self.chains[chains_before..]
                .last()
                .and_then(|chain| chain.decided.as_ref())
                .map(|decided| decided.outer);
            // `move` copies `decided_outer` in, so the closure doesn't borrow `self`.
            let settle = move |may_not_run: Option<Condition>| match (decided_outer, may_not_run) {
                (Some(outer), Some(Condition::If)) => outer,
                _ => may_not_run,
            };
            let location = |line: u32| Location {
                file: file.path.clone(),
                line: Some(line),
            };
            // Every layer from this file gets the reading lines' doubts, and may not
            // run if a `return` before it did.
            let extra = |doubts: &mut Vec<Doubt>| {
                for doubt in &after_return {
                    add(doubts, doubt.clone());
                }
                for doubt in &reading.doubts {
                    add(doubts, doubt.clone());
                }
            };
            let layer = |line: u32,
                         value: Option<Vec<u8>>,
                         doubts: Vec<Doubt>,
                         skipped: &Option<SkipReason>,
                         effect: Effect| Layer {
                origin: file.origin,
                location: Some(location(line)),
                via: reading.via.clone(),
                value: value.map(RawText::from),
                provenance: Provenance::Parsed,
                doubts,
                skipped: skipped.clone(),
                effect,
            };

            match statement {
                Statement::Assign {
                    name,
                    value,
                    line,
                    exported,
                    may_not_run,
                } => {
                    let known = &self.known;
                    let lookup = |n: &[u8]| known.get(n).and_then(|k| k.value.clone());
                    let expanded = value.expand(&lookup);
                    let effect = effect_of(name, value, &lookup);
                    let mut doubts =
                        assignment_doubts(settle(*may_not_run), &expanded, known, &self.from_login);
                    extra(&mut doubts);
                    if uses_a_variable(&expanded) {
                        for path in &self.unfollowed {
                            add(&mut doubts, Doubt::AfterUnfollowed(path.clone()));
                        }
                    }
                    let holds_secret = holds_secret(name, &expanded, known);
                    if holds_secret {
                        self.stacks.hide(name);
                    }
                    let exported = *exported
                        || self.is_exported(name)
                        || self.export_all == ExportAll::On(None);
                    if exported {
                        let value = Some(expanded.value.clone());
                        let layer =
                            layer(*line, value, doubts.clone(), &skipped_here, effect.clone());
                        self.stacks.push(name, layer);
                    } else if let ExportAll::On(Some(condition)) = self.export_all {
                        // This layer's own doubt, as below: a later `export` is sure.
                        let mut layer_doubts = doubts.clone();
                        if !layer_doubts
                            .iter()
                            .any(|d| matches!(d, Doubt::MayNotRun(_)))
                        {
                            layer_doubts.insert(0, Doubt::MayNotRun(condition));
                        }
                        let value = Some(expanded.value.clone());
                        let layer =
                            layer(*line, value, layer_doubts, &skipped_here, effect.clone());
                        self.stacks.push(name, layer);
                    } else if let Some(places) = self.elsewhere.get(name) {
                        // Exported only if another source exported it first. The doubt is
                        // this layer's own: a later `export` is sure, so it doesn't carry.
                        let mut layer_doubts = doubts.clone();
                        add(
                            &mut layer_doubts,
                            Doubt::MayNotReachEnvironment(places.clone()),
                        );
                        let value = Some(expanded.value.clone());
                        let layer =
                            layer(*line, value, layer_doubts, &skipped_here, effect.clone());
                        self.stacks.push(name, layer);
                    }
                    if reads {
                        let entry = Known {
                            value: Some(expanded.value),
                            exported,
                            doubts,
                            location: Some(location(*line)),
                            effect,
                            branches: Vec::new(),
                            holds_secret,
                        };
                        self.known.insert(name.clone(), entry);
                    }
                }
                Statement::Export {
                    name,
                    line,
                    may_not_run,
                } => {
                    let Some(entry) = self.known.get(name) else {
                        if reads {
                            let entry = Known {
                                value: None,
                                exported: true,
                                doubts: Vec::new(),
                                location: None,
                                effect: Effect::Replaces,
                                branches: Vec::new(),
                                holds_secret: false,
                            };
                            self.known.insert(name.clone(), entry);
                        }
                        continue;
                    };
                    if entry.exported {
                        continue;
                    }
                    // A shell variable reaches the environment here, with its value and
                    // the doubts of the line that set it. After branches that set it
                    // differently, one layer for each of them (spec §7.2).
                    let alternatives = if entry.branches.is_empty() {
                        vec![entry.clone()]
                    } else {
                        entry.branches.clone()
                    };
                    for alternative in alternatives {
                        let Some(value) = alternative.value else {
                            continue;
                        };
                        let mut doubts = alternative.doubts;
                        if let Some(condition) = settle(*may_not_run) {
                            add(&mut doubts, Doubt::MayNotRun(condition));
                        }
                        extra(&mut doubts);
                        let layer = layer(
                            *line,
                            Some(value),
                            doubts,
                            &skipped_here,
                            alternative.effect,
                        );
                        self.stacks.push(name, layer);
                    }
                    if reads && let Some(entry) = self.known.get_mut(name) {
                        entry.exported = true;
                    }
                }
                Statement::Unset {
                    name,
                    line,
                    may_not_run,
                } => {
                    if self.is_exported(name) {
                        let mut doubts: Vec<Doubt> = settle(*may_not_run)
                            .map(Doubt::MayNotRun)
                            .into_iter()
                            .collect();
                        extra(&mut doubts);
                        let layer = layer(*line, None, doubts, &skipped_here, Effect::Replaces);
                        self.stacks.push(name, layer);
                    }
                    if reads {
                        self.known.remove(name);
                    }
                }
                Statement::Source {
                    written,
                    line,
                    may_not_run,
                    ..
                } => {
                    // The collector's entry for this line, if it made one.
                    let Some(source) =
                        sources.next_if(|s| s.line == *line && &s.written == written)
                    else {
                        continue;
                    };
                    let not_readable = source.file.as_ref().is_some_and(|f| {
                        f.parsed
                            .notes
                            .iter()
                            .any(|n| matches!(n, FileNote::NotReadable { .. }))
                    });
                    let unread = matches!(
                        source.outcome,
                        Sourced::PathNotKnown | Sourced::TooDeep | Sourced::Loop
                    ) || not_readable;
                    if unread {
                        if reads && !self.unfollowed.contains(&source.path) {
                            self.unfollowed.push(source.path.clone());
                        }
                        continue;
                    }
                    let Some(sourced) = &source.file else {
                        continue;
                    };
                    let mut inner = Reading {
                        via: reading.via.clone(),
                        doubts: reading.doubts.clone(),
                        skipped: skipped_here.clone(),
                    };
                    inner.via.push(location(*line));
                    if let Some(condition) = settle(*may_not_run) {
                        let doubt = Doubt::ReadConditionally {
                            at: location(*line),
                            condition,
                        };
                        add(&mut inner.doubts, doubt);
                    }
                    for doubt in &after_return {
                        add(&mut inner.doubts, doubt.clone());
                    }
                    self.file(sourced, &inner);
                }
                Statement::ExportAll {
                    on, may_not_run, ..
                } if reads => {
                    self.export_all = match (on, settle(*may_not_run), self.export_all) {
                        // On already, and sure.
                        (true, Some(_), ExportAll::On(None)) => ExportAll::On(None),
                        (true, condition, _) => ExportAll::On(condition),
                        // Still on if the `set +a` didn't run.
                        (false, Some(condition), ExportAll::On(None)) => {
                            ExportAll::On(Some(condition))
                        }
                        // Usually the pair of one that depended on the same thing.
                        (false, ..) => ExportAll::Off,
                    };
                }
                Statement::ExportAll { .. } => {}
                // What it sets isn't known here; `how-to` looks at these itself.
                Statement::Eval { .. } => {}
                Statement::InteractiveCheck { line } => {
                    if self.shell == Shell::NonInteractive && skipped.is_none() {
                        skipped = Some(SkipReason::NotInteractive {
                            at: location(*line),
                        });
                    }
                }
                // A `return` in a branch that doesn't run changes nothing.
                Statement::Return { .. } if in_branch_not_run.is_some() => {}
                Statement::Return { line, may_not_run } => match settle(*may_not_run) {
                    Some(condition) => after_return.push(Doubt::AfterReturn {
                        at: location(*line),
                        condition,
                    }),
                    // Unconditional: the rest of the file never runs.
                    None => break,
                },
                Statement::Branches(Branches::Start) => self.chains.push(Chain {
                    before: self.known.clone(),
                    branches: Vec::new(),
                    decided: None,
                    in_else: false,
                }),
                Statement::FolderCheck {
                    line,
                    folder,
                    outer,
                } => {
                    let at = location(*line);
                    let decided = self.look(folder).map(|(there, path)| Decided {
                        first_runs: there,
                        why_not: Some(if there {
                            SkipReason::FolderThere { path, at }
                        } else {
                            SkipReason::NoFolder { path, at }
                        }),
                        outer: *outer,
                    });
                    self.decide(decided, chains_before);
                }
                Statement::ListCheck {
                    line,
                    name,
                    entry,
                    outer,
                } => {
                    let decided = self.in_list(name, entry).map(|(has, entry)| Decided {
                        first_runs: !has,
                        why_not: has.then(|| SkipReason::InListAlready {
                            entry,
                            name: RawText::from(name.as_slice()),
                            at: location(*line),
                        }),
                        outer: *outer,
                    });
                    self.decide(decided, chains_before);
                }
                Statement::Branches(next @ (Branches::Next | Branches::Else)) => {
                    // The next branch starts from the state before the chain.
                    if let Some(chain) = self.chains.last_mut() {
                        let finished = std::mem::replace(&mut self.known, chain.before.clone());
                        chain.branches.push(finished);
                        chain.in_else = *next == Branches::Else;
                    }
                }
                Statement::Branches(Branches::End) => self.end_chain(),
            }
        }
        while self.chains.len() > chains_before {
            self.end_chain();
        }
    }

    /// Ends the innermost chain: each name any branch changed takes the last such
    /// branch's state, as a later line would see it (spec §7.2); a name set without
    /// being exported keeps every branch's, for an `export` after the chain.
    fn end_chain(&mut self) {
        let Some(mut chain) = self.chains.pop() else {
            return;
        };
        // `take` leaves an empty map behind; `merged` fills it again below.
        chain.branches.push(std::mem::take(&mut self.known));
        let mut names: Vec<&Vec<u8>> = chain.before.keys().collect();
        for branch in &chain.branches {
            names.extend(branch.keys());
        }
        names.sort();
        names.dedup();

        let mut merged = chain.before.clone();
        for name in names {
            let before = chain.before.get(name);
            // What each branch that changed the name left: `None` if it unset it.
            let changed: Vec<Option<&Known>> = chain
                .branches
                .iter()
                .map(|branch| branch.get(name))
                .filter(|entry| *entry != before)
                .collect();
            match changed.last() {
                None => {}
                Some(None) => {
                    merged.remove(name);
                }
                Some(Some(last)) => {
                    let mut entry = (*last).clone();
                    if !entry.exported {
                        // `flatten` skips the branches that unset it.
                        let alternatives: Vec<Known> = changed
                            .iter()
                            .flatten()
                            .filter(|known| !known.exported)
                            .flat_map(|known| {
                                if known.branches.is_empty() {
                                    vec![(*known).clone()]
                                } else {
                                    known.branches.clone()
                                }
                            })
                            .collect();
                        entry.branches = if alternatives.len() > 1 {
                            alternatives
                        } else {
                            Vec::new()
                        };
                    }
                    merged.insert(name.clone(), entry);
                }
            }
        }
        self.known = merged;
    }

    /// Gives a check's outcome to its chain: the one this file opened last (the parser puts
    /// a check right after its chain's start). `chains_before`: how many the files reading
    /// this one have open.
    fn decide(&mut self, decided: Option<Decided>, chains_before: usize) {
        if self.chains.len() > chains_before
            && let Some(chain) = self.chains.last_mut()
        {
            chain.decided = decided;
        }
    }

    /// Whether the list `name` has the folder `entry`, with the folder (spec §7.2): `None`
    /// when a part of either isn't known, or a line that may not run makes the difference.
    /// A file not read doesn't count against it, as for a folder check.
    fn in_list(&self, name: &[u8], entry: &Word) -> Option<(bool, RawText)> {
        let known = |name: &[u8]| {
            let entry = self.known.get(name)?;
            let partly = |doubt: &Doubt| matches!(doubt, Doubt::PartlyKnown(_));
            // Branches that set it differently: which value it has isn't known.
            let sure = entry.branches.is_empty() && !entry.doubts.iter().any(partly);
            sure.then(|| entry.value.clone()).flatten()
        };
        if !self.is_exported(name) {
            return None;
        }
        let value = known(name)?;
        // The folder has to be sure: any doubt on a line it is filled in from is one too many.
        let expanded = entry.expand(&|name| {
            let doubts = &self.known.get(name)?.doubts;
            doubts.is_empty().then(|| known(name)).flatten()
        });
        let entry = expanded.value;
        let is_pattern = entry
            .iter()
            .any(|b| matches!(b, b'*' | b'?' | b'[' | b'\\'));
        if !expanded.unknown.is_empty() || !entry.starts_with(b"/") || is_pattern {
            return None;
        }
        // The value as it is with every line run, then whether each line was needed for it:
        // `surely` holds when no line that may not run did, `maybe` when any line did.
        let start = self.start.iter().find(|(n, _)| n.as_bytes() == name);
        let start = start.and_then(|(_, value)| value.as_ref());
        let mut surely = start.is_some_and(|value| has_entry(value.as_bytes(), &entry));
        // A value from before the files that isn't known may have it.
        let mut maybe = start.is_none_or(|value| ends_a_part(value.as_bytes(), &entry));
        for layer in self.stacks.of(name).iter().filter(|l| l.skipped.is_none()) {
            let runs = layer.sure_to_run();
            match &layer.effect {
                Effect::Adds { before, after } => {
                    let added = [before.as_bytes(), after.as_bytes()];
                    surely |= runs && added.iter().any(|part| has_entry(part, &entry));
                    maybe |= added.iter().any(|part| ends_a_part(part, &entry));
                }
                Effect::Replaces => {
                    // `None`: an `unset`.
                    let set = layer.value.as_ref().map_or(&b""[..], RawText::as_bytes);
                    surely = has_entry(set, &entry) && (runs || surely);
                    maybe = ends_a_part(set, &entry) || (maybe && !runs);
                }
            }
        }
        let now = ends_a_part(&value, &entry);
        let has = match (surely && now, maybe || now) {
            (true, _) => true,
            (false, false) => false,
            (false, true) => return None,
        };
        Some((has, RawText::from(entry)))
    }

    /// Whether the folder `folder` names is there, with its path (spec §7.2): `None`
    /// when the path isn't fully known or absolute, or the collector couldn't look.
    fn look(&self, folder: &Word) -> Option<(bool, RawText)> {
        let lookup = |name: &[u8]| self.known.get(name).and_then(|k| k.value.clone());
        let expanded = folder.expand(&lookup);
        if !expanded.unknown.is_empty() || !expanded.value.starts_with(b"/") {
            return None;
        }
        let path = RawText::from(expanded.value);
        let there = match (self.folders?)(&path) {
            OnDisk::Folder => true,
            OnDisk::NotAFolder | OnDisk::Missing => false,
            OnDisk::CouldNotLook(_) => return None,
        };
        Some((there, path))
    }

    fn is_exported(&self, name: &[u8]) -> bool {
        self.known.get(name).is_some_and(|entry| entry.exported)
    }
}

/// Whether `entry` is one of the entries of `list`.
fn has_entry(list: &[u8], entry: &[u8]) -> bool {
    list.split(|&byte| byte == b':').any(|part| part == entry)
}

/// Whether a list check (spec §7.2) finds `entry` in `list`, as the shell does it: at the
/// end, or before a `:`. So `/opt/snap/bin` counts as `/snap/bin` too.
fn ends_a_part(list: &[u8], entry: &[u8]) -> bool {
    list.split(|&byte| byte == b':')
        .any(|part| part.ends_with(entry))
}

/// Whether the value uses a variable (`$NAME`, `~`), so a file not read before it could
/// have changed it. `$(…)` alone doesn't count: it is unknown either way.
fn uses_a_variable(expanded: &Expanded) -> bool {
    !expanded.filled.is_empty()
        || expanded
            .unknown
            .iter()
            .any(|missing| matches!(missing, Missing::Reference(_)))
}

/// Whether the value of `name` has another variable's hidden value in it (spec §11). Not for
/// a list of folders: `KEYCLOAK_HOME` in `PATH` would hide all of it.
fn holds_secret(name: &[u8], expanded: &Expanded, known: &HashMap<Vec<u8>, Known>) -> bool {
    lists::kind(name).is_none()
        && expanded.filled.iter().any(|used| {
            known.get(used).is_some_and(|entry| {
                // `${NAME:+word}` uses the name, not its value.
                let value = entry.value.as_deref().unwrap_or_default();
                !value.is_empty()
                    && masking::find(&expanded.value, value).is_some()
                    && (entry.holds_secret || masking::is_secret(used, value))
            })
        })
}

/// The doubts of an assignment: whether it runs, what in its value is unknown, and which
/// earlier lines it was filled in from (spec §5, §7.2).
fn assignment_doubts(
    may_not_run: Option<Condition>,
    expanded: &Expanded,
    known: &HashMap<Vec<u8>, Known>,
    from_login: &HashSet<Vec<u8>>,
) -> Vec<Doubt> {
    let mut doubts = Vec::new();
    if let Some(condition) = may_not_run {
        doubts.push(Doubt::MayNotRun(condition));
    }
    let mut unknown: Vec<Unknown> = expanded
        .unknown
        .iter()
        .map(|missing| match missing {
            Missing::Reference(name) if from_login.contains(name) => {
                Unknown::FromLogin(RawText::from(name.as_slice()))
            }
            Missing::Reference(name) => Unknown::Unseen(RawText::from(name.as_slice())),
            Missing::Runtime(source) => Unknown::Runtime(RawText::from(source.as_slice())),
        })
        .collect();
    // The earlier lines filled in that are themselves estimated: an exact line (no
    // doubts) can't make this value wrong, so it isn't named (spec §5).
    let mut from = Vec::new();
    for name in &expanded.filled {
        let Some(entry) = known.get(name) else {
            continue;
        };
        let Some(location) = &entry.location else {
            continue;
        };
        if entry.doubts.is_empty() {
            continue;
        }
        from.push(location.clone());
        // Their unknown parts are in this value now too.
        for doubt in &entry.doubts {
            if let Doubt::PartlyKnown(parts) = doubt {
                for part in parts {
                    if !unknown.contains(part) {
                        unknown.push(part.clone());
                    }
                }
            }
        }
    }
    if !unknown.is_empty() {
        doubts.push(Doubt::PartlyKnown(unknown));
    }
    if !from.is_empty() {
        doubts.push(Doubt::FromOtherLines(from));
    }
    doubts
}

/// Adds `doubt` unless it is there already.
fn add(doubts: &mut Vec<Doubt>, doubt: Doubt) {
    if !doubts.contains(&doubt) {
        doubts.push(doubt);
    }
}

/// Each file's notes, saying which file they are about, the files it reads included.
pub fn notes(files: &[StartupFile]) -> Vec<Note> {
    let mut notes = Vec::new();
    for file in files {
        notes.extend(file.notes().into_iter().map(|note| Note::File {
            file: file.path.clone(),
            note,
        }));
        let sourced: Vec<StartupFile> =
            file.sources.iter().filter_map(|s| s.file.clone()).collect();
        notes.extend(self::notes(&sourced));
    }
    notes
}

/// The files the shell reads in `files` that the app didn't (spec §10, What wasn't
/// checked), each once by path, with every way it is reached. Files a context passes over
/// don't count: the shell doesn't read what they would.
pub fn not_checked(files: &[StartupFile]) -> Vec<NotChecked> {
    let mut found = Vec::new();
    for file in files {
        gather_not_checked(file, &[], &mut found);
    }
    found
}

/// [`not_checked`] for one file reached through `via`, and the files it reads.
fn gather_not_checked(file: &StartupFile, via: &[Location], found: &mut Vec<NotChecked>) {
    if file.skipped.is_some() {
        return;
    }
    let not_readable = file.parsed.notes.iter().find_map(|note| match note {
        FileNote::NotReadable { error } => Some(error.clone()),
        _ => None,
    });
    if let Some(error) = not_readable {
        let why = WhyNotChecked::NotReadable { error };
        add_not_checked(found, &file.path, why, via.to_vec());
    }
    for source in &file.sources {
        let mut reached = via.to_vec();
        reached.push(Location {
            file: file.path.clone(),
            line: Some(source.line),
        });
        let why = match source.outcome {
            Sourced::PathNotKnown => Some(WhyNotChecked::PathNotKnown),
            Sourced::TooDeep => Some(WhyNotChecked::TooDeep),
            Sourced::Loop => Some(WhyNotChecked::Loop),
            Sourced::Followed | Sourced::NotThere | Sourced::SetsNothing => None,
        };
        if let Some(why) = why {
            add_not_checked(found, &source.path, why, reached.clone());
        }
        if let Some(read) = &source.file {
            gather_not_checked(read, &reached, found);
        }
    }
}

/// Adds `path`, or one more way to reach it if it is there already. An empty `reached`:
/// the shell reads it directly.
fn add_not_checked(
    found: &mut Vec<NotChecked>,
    path: &RawText,
    why: WhyNotChecked,
    reached: Vec<Location>,
) {
    let entry = match found.iter_mut().position(|entry| &entry.path == path) {
        Some(index) => &mut found[index],
        None => {
            found.push(NotChecked {
                path: path.clone(),
                why,
                reached: Vec::new(),
            });
            // Just pushed, so there is a last one.
            found.last_mut().expect("an entry was just added")
        }
    };
    if !reached.is_empty() && !entry.reached.contains(&reached) {
        entry.reached.push(reached);
    }
}

/// The notes to show under "Worth knowing" (spec §10), each once: what the user could act on
/// or be misled by. A note that a line reads another file isn't: By place shows it at that
/// line, and a file the app couldn't check is in [`not_checked`]'s list, as is one that
/// couldn't be read.
pub fn worth_knowing(notes: Vec<Note>) -> Vec<Note> {
    let said_elsewhere = |note: &Note| {
        matches!(
            note,
            Note::File {
                note: FileNote::NotReadable { .. }
                    | FileNote::Line {
                        note: LineNote::ReadsAnotherFile { .. },
                        ..
                    },
                ..
            }
        )
    };
    let mut kept: Vec<Note> = Vec::new();
    for note in notes {
        // A file read more than once gives the same notes each time.
        if !said_elsewhere(&note) && !kept.contains(&note) {
            kept.push(note);
        }
    }
    kept
}

/// Layers by variable, keeping the order names were first seen.
#[derive(Default)]
struct Stacks {
    order: Vec<Vec<u8>>,
    layers: HashMap<Vec<u8>, Vec<Layer>>,
    /// The names with another variable's hidden value in one of their layers.
    hidden: HashSet<Vec<u8>>,
}

impl Stacks {
    fn push(&mut self, name: &[u8], layer: Layer) {
        // The `entry` API looks the key up once, and inserts only if it is missing.
        let layers = self.layers.entry(name.to_vec()).or_insert_with(|| {
            self.order.push(name.to_vec());
            Vec::new()
        });
        layers.push(layer);
    }

    fn hide(&mut self, name: &[u8]) {
        self.hidden.insert(name.to_vec());
    }

    /// The layers of `name` so far; none if nothing set it.
    fn of(&self, name: &[u8]) -> &[Layer] {
        self.layers.get(name).map_or(&[], Vec::as_slice)
    }

    fn into_vars(mut self) -> Vec<Var> {
        self.order
            .into_iter()
            .map(|name| {
                let layers = self.layers.remove(&name).unwrap_or_default();
                let hidden = self.hidden.contains(&name);
                let mut var = Var::new(RawText::from(name), layers);
                var.sensitive |= hidden;
                var
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Consequence, FileNote, LineNote, LineProblem};
    use crate::startup::{environment_d, pam_env, shell};

    fn file(origin: Origin, path: &str, parsed: Parsed) -> StartupFile {
        StartupFile {
            origin,
            path: RawText::from(path),
            skipped: None,
            parsed,
            by_language: false,
            sources: Vec::new(),
        }
    }

    fn shell_file(path: &str, text: &str) -> StartupFile {
        file(Origin::Profile, path, shell::parse(text.as_bytes()))
    }

    fn home() -> Vec<(RawText, Option<RawText>)> {
        vec![(RawText::from("HOME"), Some(RawText::from("/home/u")))]
    }

    /// Each variable's layers in short form: "file:line=value" with `~` for estimated,
    /// `-` for unset and `[skipped]`.
    fn stacks(vars: &[Var]) -> Vec<String> {
        vars.iter()
            .map(|var| {
                let layers: Vec<String> = var
                    .layers
                    .iter()
                    .map(|layer| {
                        let location = layer.location.as_ref().unwrap();
                        format!(
                            "{}:{}{}{}{}",
                            location.file.to_string_lossy(),
                            location.line.unwrap(),
                            match &layer.value {
                                Some(value) => format!("={}", value.to_string_lossy()),
                                None => "-".into(),
                            },
                            if layer.has_doubts() { "~" } else { "" },
                            if layer.skipped.is_some() {
                                "[skipped]"
                            } else {
                                ""
                            },
                        )
                    })
                    .collect();
                format!("{} {}", var.name.to_string_lossy(), layers.join(" "))
            })
            .collect()
    }

    #[test]
    fn layers_follow_the_files_in_order() {
        let files = [
            file(
                Origin::SystemEnvironmentFile,
                "/etc/environment",
                pam_env::parse(b"PATH=/usr/bin:/bin\nLANG=C\n"),
            ),
            shell_file("/etc/profile", "export PATH=\"/usr/local/bin:$PATH\"\n"),
            shell_file(
                "~/.profile",
                "\nexport PATH=\"$HOME/bin:$PATH\"\nexport EDITOR=vim\n",
            ),
        ];
        let vars = assemble(&files, &home(), Shell::Interactive);
        assert_eq!(
            stacks(&vars),
            [
                "PATH /etc/environment:1=/usr/bin:/bin /etc/profile:1=/usr/local/bin:/usr/bin:/bin ~/.profile:2=/home/u/bin:/usr/local/bin:/usr/bin:/bin",
                "LANG /etc/environment:2=C",
                "EDITOR ~/.profile:3=vim",
            ]
        );
        assert_eq!(
            vars[0].resolved(),
            Some(&RawText::from("/home/u/bin:/usr/local/bin:/usr/bin:/bin"))
        );
    }

    /// `name` set in the environment by another source, at `place` (line 1).
    fn elsewhere(name: &str, place: &str) -> Elsewhere {
        let location = Location {
            file: RawText::from(place),
            line: Some(1),
        };
        Elsewhere::from([(name.as_bytes().to_vec(), vec![location])])
    }

    #[test]
    fn a_plain_assignment_may_reach_the_environment_when_exported_elsewhere() {
        let files = [shell_file(
            "~/.profile",
            "JAVA_HOME=/opt/java\nHISTSIZE=1000\nexport JAVA_HOME\n",
        )];
        let others = elsewhere("JAVA_HOME", "/etc/environment.d/50-java.conf");
        let vars = assemble_beside(&files, &[], &others, Shell::Interactive, None);
        // HISTSIZE: a shell variable, no source exports it.
        assert_eq!(
            stacks(&vars),
            ["JAVA_HOME ~/.profile:1=/opt/java~ ~/.profile:3=/opt/java"]
        );
        assert_eq!(
            layer_of(&vars, "JAVA_HOME", 0).doubts,
            [Doubt::MayNotReachEnvironment(vec![Location {
                file: RawText::from("/etc/environment.d/50-java.conf"),
                line: Some(1),
            }])]
        );
        // The export is sure, and doesn't carry the doubt.
        assert!(layer_of(&vars, "JAVA_HOME", 1).doubts.is_empty());
    }

    #[test]
    fn an_exported_name_needs_no_evidence_from_elsewhere() {
        let files = [shell_file("~/.profile", "export A=1\nA=2\n")];
        let others = elsewhere("A", "/etc/environment");
        let vars = assemble_beside(&files, &[], &others, Shell::Interactive, None);
        assert!(layer_of(&vars, "A", 1).doubts.is_empty());
    }

    #[test]
    fn the_names_a_group_sets_in_the_environment() {
        let files = [
            file(
                Origin::SystemEnvironmentFile,
                "/etc/environment",
                pam_env::parse(b"A=1\nB=2\n"),
            ),
            shell_file("~/.profile", "export A=3\nunset B\n"),
        ];
        let vars = assemble(&files, &[], Shell::Interactive);
        let at = |file: &str, line| Location {
            file: RawText::from(file),
            line: Some(line),
        };
        // B is unset last, but a context that skips ~/.profile still gets it: every
        // place that sets a value counts.
        assert_eq!(
            set_in_environment(&vars),
            Elsewhere::from([
                (
                    b"A".to_vec(),
                    vec![at("/etc/environment", 1), at("~/.profile", 1)]
                ),
                (b"B".to_vec(), vec![at("/etc/environment", 2)]),
            ])
        );
    }

    #[test]
    fn a_shell_variable_counts_once_exported() {
        let files = [shell_file(
            "~/.profile",
            "JAVA=/opt/java\nexport PATH=\"$JAVA/bin\"\nexport JAVA\n",
        )];
        assert_eq!(
            stacks(&assemble(&files, &[], Shell::Interactive)),
            [
                "PATH ~/.profile:2=/opt/java/bin",
                "JAVA ~/.profile:3=/opt/java"
            ]
        );
    }

    #[test]
    fn assigning_an_exported_name_needs_no_export() {
        let files = [
            file(
                Origin::SystemEnvironmentFile,
                "/etc/environment",
                pam_env::parse(b"PATH=/bin\n"),
            ),
            shell_file("~/.profile", "PATH=\"$HOME/bin:$PATH\"\nLOCAL=1\n"),
        ];
        assert_eq!(
            stacks(&assemble(&files, &home(), Shell::Interactive)),
            ["PATH /etc/environment:1=/bin ~/.profile:1=/home/u/bin:/bin"]
        );
    }

    #[test]
    fn assigning_an_inherited_name_needs_no_export() {
        // Ubuntu's default ~/.profile: PATH comes from the login, value unknown here.
        let start = [
            (RawText::from("HOME"), Some(RawText::from("/home/u"))),
            (RawText::from("PATH"), None),
        ];
        let files = [shell_file(
            "~/.profile",
            "PATH=\"$HOME/bin:$PATH\"\nPATH=\"$HOME/.local/bin:$PATH\"\n",
        )];
        assert_eq!(
            stacks(&assemble(&files, &start, Shell::Interactive)),
            [
                "PATH ~/.profile:1=/home/u/bin:$PATH~ ~/.profile:2=/home/u/.local/bin:/home/u/bin:$PATH~"
            ]
        );
    }

    #[test]
    fn export_first_then_assign() {
        let files = [shell_file("~/.profile", "export LATER\nLATER=1\n")];
        assert_eq!(
            stacks(&assemble(&files, &[], Shell::Interactive)),
            ["LATER ~/.profile:2=1"]
        );
    }

    #[test]
    fn a_skipped_file_shows_but_changes_nothing() {
        let mut profile = shell_file("~/.profile", "export EDITOR=nano\nexport A=$EDITOR\n");
        profile.skipped = Some(SkipReason::NotFirstExisting {
            read_instead: RawText::from("~/.bash_profile"),
            among: vec![],
        });
        let files = [
            shell_file("~/.bash_profile", "export EDITOR=vim\n"),
            profile,
            shell_file("~/.extra", "export B=$EDITOR\n"),
        ];
        let vars = assemble(&files, &[], Shell::Interactive);
        assert_eq!(
            stacks(&vars),
            [
                "EDITOR ~/.bash_profile:1=vim ~/.profile:1=nano[skipped]",
                "A ~/.profile:2=vim[skipped]",
                "B ~/.extra:1=vim",
            ]
        );
        assert_eq!(vars[0].resolved(), Some(&RawText::from("vim")));
        assert_eq!(vars[1].resolved(), None);
    }

    #[test]
    fn unset_gives_an_unset_layer() {
        let files = [shell_file(
            "~/.profile",
            "export A=1\nunset A\nunset NEVER_SET\n",
        )];
        let vars = assemble(&files, &[], Shell::Interactive);
        assert_eq!(stacks(&vars), ["A ~/.profile:1=1 ~/.profile:2-"]);
        assert_eq!(vars[0].resolved(), None);
    }

    #[test]
    fn uncertain_lines_are_estimated() {
        let files = [shell_file(
            "~/.profile",
            "if [ -d ~/bin ]; then\n  export CHOSEN=yes\nfi\n",
        )];
        assert_eq!(
            stacks(&assemble(&files, &[], Shell::Interactive)),
            ["CHOSEN ~/.profile:2=yes~"]
        );
    }

    /// The doubts of `name`'s layers, one list per layer.
    fn doubts_of(vars: &[Var], name: &str) -> Vec<Vec<Doubt>> {
        let var = vars
            .iter()
            .find(|var| var.name == RawText::from(name))
            .unwrap();
        var.layers
            .iter()
            .map(|layer| layer.doubts.clone())
            .collect()
    }

    fn at(file: &str, line: u32) -> Location {
        Location {
            file: RawText::from(file),
            line: Some(line),
        }
    }

    #[test]
    fn each_condition_is_named() {
        let files = [shell_file(
            "~/.profile",
            "if a; then export A=1; fi\ncase x in y) export B=1;; esac\n\
             for i in 1; do export C=1; done\n{ export D=1; }\ntrue && export E=1\n\
             if a; then { export F=1; }; fi\n",
        )];
        let vars = assemble(&files, &[], Shell::Interactive);
        for (name, condition) in [
            ("A", Condition::If),
            ("B", Condition::Case),
            ("C", Condition::Loop),
            ("D", Condition::Braces),
            ("E", Condition::AndOr),
            // Nested: the innermost block decides.
            ("F", Condition::Braces),
        ] {
            assert_eq!(
                doubts_of(&vars, name),
                [vec![Doubt::MayNotRun(condition)]],
                "{name}"
            );
        }
    }

    #[test]
    fn unknown_parts_say_where_they_come_from() {
        let start = [
            (RawText::from("HOME"), Some(RawText::from("/home/u"))),
            (RawText::from("PATH"), None),
        ];
        let files = [shell_file(
            "~/.profile",
            "export X=\"$PATH:${XDG_CACHE_HOME:-$HOME/.cache}:$(id -u)\"\n",
        )];
        assert_eq!(
            doubts_of(&assemble(&files, &start, Shell::Interactive), "X"),
            [vec![Doubt::PartlyKnown(vec![
                Unknown::FromLogin(RawText::from("PATH")),
                Unknown::Unseen(RawText::from("XDG_CACHE_HOME")),
                Unknown::Runtime(RawText::from("$(id -u)")),
            ])]]
        );
    }

    #[test]
    fn a_value_from_the_account_adds_no_doubt() {
        // HOME is the account's own home folder: exact, so `$HOME/bin` is too.
        let files = [shell_file("~/.profile", "export BIN=\"$HOME/bin\"\n")];
        let vars = assemble(&files, &home(), Shell::Interactive);
        assert_eq!(doubts_of(&vars, "BIN"), [Vec::<Doubt>::new()]);
        assert!(!vars[0].layers[0].has_doubts());
    }

    #[test]
    fn values_filled_in_from_earlier_lines_name_them() {
        let files = [
            shell_file("/etc/profile", "true && export A=1\n"),
            shell_file("~/.profile", "if a; then B=2; fi\nexport C=\"$A:$B:$A\"\n"),
        ];
        assert_eq!(
            doubts_of(&assemble(&files, &[], Shell::Interactive), "C"),
            [vec![Doubt::FromOtherLines(vec![
                at("/etc/profile", 1),
                at("~/.profile", 1)
            ])]]
        );
    }

    #[test]
    fn an_exact_earlier_line_is_not_named() {
        // dotnet.sh: line 1 is exact (only $HOME), so line 2 is worked out from nothing
        // that could be wrong.
        let files = [shell_file(
            "/etc/profile.d/dotnet.sh",
            "T=\"$HOME/.dotnet/tools\"\nexport D=\"$T\"\n",
        )];
        assert_eq!(
            doubts_of(&assemble(&files, &home(), Shell::Interactive), "D"),
            [Vec::<Doubt>::new()]
        );
    }

    /// The names marked as holding a secret, once these files are read (spec §11).
    fn hidden(files: &[StartupFile]) -> Vec<String> {
        assemble(files, &home(), Shell::Interactive)
            .into_iter()
            .filter(|var| var.sensitive)
            .map(|var| var.name.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn a_value_made_from_a_hidden_one_is_hidden() {
        let text = "\
export GH_TOKEN=abc123
export HEADERS=\"Bearer $GH_TOKEN\"
export CURL_OPTS=\"-H '$HEADERS'\"
export DB=postgres://u:pw@host/db
export COPY=${DB:-none}
secret=xyz
OPTS=\"-s $secret\"
export OPTS
export HAS=${GH_TOKEN:+yes}
export OTHER=\"$GH_TOKENS plain\"
";
        assert_eq!(
            hidden(&[shell_file("~/.profile", text)]),
            ["GH_TOKEN", "HEADERS", "CURL_OPTS", "DB", "COPY", "OPTS"]
        );
        // Whatever sets it later, and in the user manager's files too.
        let files = [file(
            Origin::EnvironmentD,
            "/etc/environment.d/a.conf",
            environment_d::parse(b"API_KEY=abc\nARGS=--key=${API_KEY}\nARGS=none\n"),
        )];
        assert_eq!(hidden(&files), ["API_KEY", "ARGS"]);
    }

    #[test]
    fn a_list_of_folders_isnt_hidden_by_a_name_in_it() {
        let text = "\
export KEYCLOAK_HOME=/opt/keycloak
export PATH=\"$KEYCLOAK_HOME/bin:$PATH\"
export TOOLS=\"$PATH\"
";
        assert_eq!(hidden(&[shell_file("~/.profile", text)]), ["KEYCLOAK_HOME"]);
    }

    /// The names that reach the environment, `?` after one that may not.
    fn reaching(files: &[StartupFile]) -> Vec<String> {
        assemble(files, &home(), Shell::Interactive)
            .into_iter()
            .map(|var| {
                let sure = var.layers.iter().all(Layer::sure_to_run);
                let name = var.name.to_string_lossy().into_owned();
                if sure { name } else { name + "?" }
            })
            .collect()
    }

    #[test]
    fn set_a_exports_what_is_set_while_it_is_on() {
        for (on, off) in [
            ("set -a", "set +a"),
            ("set -ea", "set +a"),
            ("set -o allexport", "set +o allexport"),
        ] {
            let text = format!("A=1\n{on}\nB=2\n{off}\nC=3\n");
            assert_eq!(reaching(&[shell_file("~/.profile", &text)]), ["B"], "{on}");
        }
        // `set --` and what follows are arguments; a subshell keeps it to itself.
        let text = "set -- -a\nA=1\n(set -a)\nB=2\nset -u -o pipefail\nC=3\n";
        assert_eq!(reaching(&[shell_file("~/.profile", text)]), [""; 0]);
    }

    #[test]
    fn set_a_that_may_not_run_leaves_a_doubt() {
        let text = "if [ -n \"$X\" ]; then\n  set -a\n  A=1\n  set +a\nfi\nB=2\n[ -n \"$X\" ] && set -a\nC=3\n";
        assert_eq!(reaching(&[shell_file("~/.profile", text)]), ["A?", "C?"]);
        // A `set +a` that may not run, too.
        let text = "set -a\nA=1\n[ -n \"$X\" ] && set +a\nB=2\n";
        assert_eq!(reaching(&[shell_file("~/.profile", text)]), ["A", "B?"]);
    }

    #[test]
    fn set_a_reaches_the_files_read_meanwhile() {
        let reading = sourcing(
            shell_file("~/.profile", "set -a\n. ~/.env\nset +a\nB=2\n"),
            2,
            "~/.env",
            "~/.env",
            Sourced::Followed,
            Some(shell_file("~/.env", "FOO=1\n")),
        );
        assert_eq!(reaching(&[reading]), ["FOO"]);
        // And one that leaves it on does so for the file that read it.
        let reading = sourcing(
            shell_file("~/.profile", ". ~/.on\nB=2\n"),
            1,
            "~/.on",
            "~/.on",
            Sourced::Followed,
            Some(shell_file("~/.on", "set -a\n")),
        );
        assert_eq!(reaching(&[reading]), ["B"]);
    }

    #[test]
    fn unknown_parts_travel_with_the_value() {
        // flatpak.sh: most of the value is an earlier line's `$(…)`.
        let start = [(RawText::from("PATH"), None)];
        let files = [
            shell_file(
                "/etc/profile.d/flatpak.sh",
                "N=$(id -u)\nexport X=\"$N:$Y\"\n",
            ),
            shell_file("~/.profile", "export P=\"$X:$PATH:$X\"\n"),
        ];
        let vars = assemble(&files, &start, Shell::Interactive);
        assert_eq!(
            doubts_of(&vars, "X"),
            [vec![
                Doubt::PartlyKnown(vec![
                    Unknown::Unseen(RawText::from("Y")),
                    Unknown::Runtime(RawText::from("$(id -u)")),
                ]),
                Doubt::FromOtherLines(vec![at("/etc/profile.d/flatpak.sh", 1)]),
            ]]
        );
        // Through two lines, each part once.
        assert_eq!(
            doubts_of(&vars, "P"),
            [vec![
                Doubt::PartlyKnown(vec![
                    Unknown::FromLogin(RawText::from("PATH")),
                    Unknown::Unseen(RawText::from("Y")),
                    Unknown::Runtime(RawText::from("$(id -u)")),
                ]),
                Doubt::FromOtherLines(vec![at("/etc/profile.d/flatpak.sh", 2)]),
            ]]
        );
    }

    #[test]
    fn export_carries_the_doubts_of_the_line_that_set_it() {
        let start = [(RawText::from("PATH"), None)];
        let files = [shell_file(
            "~/.profile",
            "J=\"$PATH\"\nif a; then export J; fi\nif b; then unset J; fi\n",
        )];
        assert_eq!(
            doubts_of(&assemble(&files, &start, Shell::Interactive), "J"),
            [
                vec![
                    Doubt::PartlyKnown(vec![Unknown::FromLogin(RawText::from("PATH"))]),
                    Doubt::MayNotRun(Condition::If),
                ],
                vec![Doubt::MayNotRun(Condition::If)],
            ]
        );
    }

    #[test]
    fn environment_d_files_expand_from_earlier_ones() {
        let files = [
            file(
                Origin::EnvironmentD,
                "/usr/lib/environment.d/10-a.conf",
                environment_d::parse(b"XDG_DATA_DIRS=/usr/share\n"),
            ),
            file(
                Origin::EnvironmentD,
                "/etc/environment.d/60-foo.conf",
                environment_d::parse(b"XDG_DATA_DIRS=/opt/foo/share:${XDG_DATA_DIRS:-/x}\n"),
            ),
        ];
        let vars = assemble(&files, &[], Shell::Interactive);
        assert_eq!(
            vars[0].resolved(),
            Some(&RawText::from("/opt/foo/share:/usr/share"))
        );
    }

    /// `parent` with its `. file` at `line` (written as `written`) resolved to `path`.
    fn sourcing(
        mut parent: StartupFile,
        line: u32,
        written: &str,
        path: &str,
        outcome: Sourced,
        file: Option<StartupFile>,
    ) -> StartupFile {
        parent.sources.push(Source {
            line,
            written: written.as_bytes().to_vec(),
            path: RawText::from(path),
            outcome,
            file,
        });
        parent
    }

    fn layer_of<'a>(vars: &'a [Var], name: &str, index: usize) -> &'a Layer {
        let var = vars
            .iter()
            .find(|var| var.name == RawText::from(name))
            .unwrap();
        &var.layers[index]
    }

    #[test]
    fn a_sourced_file_comes_in_place_with_its_reading_line() {
        let bashrc = shell_file("~/.bashrc", "export C=/opt\nexport A=2\n");
        let profile = sourcing(
            shell_file(
                "~/.profile",
                "export A=1\nif [ -f ~/.bashrc ]; then . ~/.bashrc; fi\nexport B=\"$C/bin\"\n",
            ),
            2,
            "~/.bashrc",
            "~/.bashrc",
            Sourced::Followed,
            Some(bashrc),
        );
        let vars = assemble(&[profile], &home(), Shell::Interactive);
        assert_eq!(
            stacks(&vars),
            [
                "A ~/.profile:1=1 ~/.bashrc:2=2~",
                "C ~/.bashrc:1=/opt~",
                "B ~/.profile:3=/opt/bin~",
            ]
        );
        let read_by = Doubt::ReadConditionally {
            at: at("~/.profile", 2),
            condition: Condition::If,
        };
        let c = layer_of(&vars, "C", 0);
        assert_eq!(c.via, [at("~/.profile", 2)]);
        assert_eq!(c.doubts, [read_by]);
        // Line 3 runs for sure, but C may not have been set: worked out from it.
        assert_eq!(
            layer_of(&vars, "B", 0).doubts,
            [Doubt::FromOtherLines(vec![at("~/.bashrc", 1)])]
        );
        assert!(layer_of(&vars, "A", 0).via.is_empty());
    }

    #[test]
    fn via_lists_every_reading_line_outermost_first() {
        let env = shell_file("~/.cargo/env", "export CARGO=1\n");
        let bashrc = sourcing(
            shell_file("~/.bashrc", "\n. \"$HOME/.cargo/env\"\n"),
            2,
            "\"$HOME/.cargo/env\"",
            "~/.cargo/env",
            Sourced::Followed,
            Some(env),
        );
        let profile = sourcing(
            shell_file("~/.profile", ". ~/.bashrc\n"),
            1,
            "~/.bashrc",
            "~/.bashrc",
            Sourced::Followed,
            Some(bashrc),
        );
        let vars = assemble(&[profile], &home(), Shell::Interactive);
        let cargo = layer_of(&vars, "CARGO", 0);
        assert_eq!(cargo.via, [at("~/.profile", 1), at("~/.bashrc", 2)]);
        // Both reading lines run for sure: nothing to doubt.
        assert!(cargo.doubts.is_empty());
    }

    #[test]
    fn a_file_not_read_casts_doubt_on_later_values_that_use_a_variable() {
        let bashrc = sourcing(
            shell_file(
                "~/.bashrc",
                ". \"$NVM_DIR/nvm.sh\"\nexport PLAIN=1\nexport P=\"$PATH:/x\"\n",
            ),
            1,
            "\"$NVM_DIR/nvm.sh\"",
            "\"$NVM_DIR/nvm.sh\"",
            Sourced::PathNotKnown,
            None,
        );
        let later = shell_file("~/.later", "export Q=\"$P\"\n");
        let start = [(RawText::from("PATH"), None)];
        let vars = assemble(&[bashrc, later], &start, Shell::Interactive);
        let not_read = Doubt::AfterUnfollowed(RawText::from("\"$NVM_DIR/nvm.sh\""));
        assert!(layer_of(&vars, "PLAIN", 0).doubts.is_empty());
        assert!(layer_of(&vars, "P", 0).doubts.contains(&not_read));
        // In later files too: the file not read could have exported anything.
        assert!(layer_of(&vars, "Q", 0).doubts.contains(&not_read));
    }

    #[test]
    fn a_missing_file_or_one_that_sets_nothing_casts_no_doubt() {
        for outcome in [Sourced::NotThere, Sourced::SetsNothing] {
            let bashrc = sourcing(
                shell_file("~/.bashrc", ". /etc/x\nexport P=\"$HOME/x\"\n"),
                1,
                "/etc/x",
                "/etc/x",
                outcome,
                None,
            );
            let vars = assemble(&[bashrc], &home(), Shell::Interactive);
            assert!(layer_of(&vars, "P", 0).doubts.is_empty(), "{outcome:?}");
        }
    }

    #[test]
    fn a_sourced_file_that_cant_be_read_casts_doubt_like_one_not_followed() {
        let mut unreadable = shell_file("/etc/secret", "");
        unreadable.parsed.notes.push(FileNote::NotReadable {
            error: crate::model::OsError {
                kind: crate::model::OsErrorKind::PermissionDenied,
                message: "Permission denied".into(),
            },
        });
        let bashrc = sourcing(
            shell_file("~/.bashrc", ". /etc/secret\nexport P=\"$HOME/x\"\n"),
            1,
            "/etc/secret",
            "/etc/secret",
            Sourced::Followed,
            Some(unreadable),
        );
        let vars = assemble(&[bashrc], &home(), Shell::Interactive);
        assert_eq!(
            layer_of(&vars, "P", 0).doubts,
            [Doubt::AfterUnfollowed(RawText::from("/etc/secret"))]
        );
    }

    /// [`assemble`] with only `/home/u/bin` there, and nothing looked at under `/locked`.
    fn assemble_looking(files: &[StartupFile]) -> Vec<Var> {
        let folders = |path: &RawText| match path.as_bytes() {
            b"/home/u/bin" => OnDisk::Folder,
            bytes if bytes.starts_with(b"/locked") => OnDisk::CouldNotLook(crate::model::OsError {
                kind: crate::model::OsErrorKind::PermissionDenied,
                message: "denied".into(),
            }),
            _ => OnDisk::Missing,
        };
        assemble_beside(
            files,
            &home(),
            &Elsewhere::new(),
            Shell::Interactive,
            Some(&folders),
        )
    }

    #[test]
    fn a_folder_check_runs_or_skips_its_branch() {
        let profile = shell_file(
            "~/.profile",
            "if [ -d \"$HOME/bin\" ]; then\n  export A=bin\nelse\n  export A=none\nfi\n\
             if test -d ~/gone; then\n  export B=gone\nelse\n  export B=none\nfi\n",
        );
        let vars = assemble_looking(&[profile]);
        // No doubt left on any of them: whether each runs is known.
        assert_eq!(
            stacks(&vars),
            [
                "A ~/.profile:2=bin ~/.profile:4=none[skipped]",
                "B ~/.profile:7=gone[skipped] ~/.profile:9=none",
            ]
        );
        let check = |line| at("~/.profile", line);
        assert_eq!(
            layer_of(&vars, "A", 1).skipped,
            Some(SkipReason::FolderThere {
                path: RawText::from("/home/u/bin"),
                at: check(1)
            })
        );
        assert_eq!(
            layer_of(&vars, "B", 0).skipped,
            Some(SkipReason::NoFolder {
                path: RawText::from("/home/u/gone"),
                at: check(6)
            })
        );
    }

    #[test]
    fn a_folder_check_stays_a_doubt_when_it_cant_be_decided() {
        // Not looked at, a part not known, a folder that couldn't be looked at, an `elif`,
        // and a test that isn't the whole condition.
        let text = "if [ -d /home/u/bin ]; then export A=1; fi\n\
                    if [ -d \"$UNSEEN/bin\" ]; then export B=1; fi\n\
                    if [ -d /locked/bin ]; then export C=1; fi\n\
                    if [ -d /home/u/bin ]; then export D=1; elif x; then export D=2; fi\n\
                    if [ -d /home/u/bin ] && x; then export E=1; fi\n";
        let vars = assemble(
            &[shell_file("~/.profile", text)],
            &home(),
            Shell::Interactive,
        );
        assert_eq!(stacks(&vars)[0], "A ~/.profile:1=1~");
        let vars = assemble_looking(&[shell_file("~/.profile", text)]);
        assert_eq!(
            stacks(&vars)[1..],
            [
                "B ~/.profile:2=1~",
                "C ~/.profile:3=1~",
                "D ~/.profile:4=1~ ~/.profile:4=2~",
                "E ~/.profile:5=1~",
            ]
        );
    }

    /// snapd's check: adds `/snap/bin` if `PATH` doesn't have it.
    const SNAPD: &str = "s=/snap/bin\n\
        if test -n \"${PATH##*${s}}\" && test -n \"${PATH##*${s}:*}\"; then\n\
        export PATH=\"$PATH:${s}\"\nfi\n";

    /// `PATH`'s layers with [`SNAPD`] read after `before`, from a login's `path`.
    fn after_snapd(path: Option<&str>, before: &str) -> Vec<Layer> {
        let start = [(RawText::from("PATH"), path.map(RawText::from))];
        let files = [shell_file("/a", before), shell_file("/snapd", SNAPD)];
        let mut vars = assemble(&files, &start, Shell::Interactive);
        let at = vars.iter().position(|var| var.name.as_bytes() == b"PATH");
        vars.swap_remove(at.expect("PATH is set")).layers
    }

    #[test]
    fn a_list_check_skips_its_lines_when_the_folder_is_there() {
        for path in ["/bin:/snap/bin", "/snap/bin:/bin", "/snap/bin"] {
            let layers = after_snapd(Some(path), "");
            let skipped = Some(SkipReason::InListAlready {
                entry: RawText::from("/snap/bin"),
                name: RawText::from("PATH"),
                at: at("/snapd", 2),
            });
            assert_eq!(layers[0].skipped, skipped, "{path}");
            assert_eq!(layers[0].doubts, [], "{path}");
        }
        // Added on the way there; other lines that may not run don't change that.
        let maybe = "export PATH=\"$PATH:/snap/bin\"\nif x; then PATH=\"/x:$PATH\"; fi\n";
        let layers = after_snapd(Some("/bin"), maybe);
        assert!(layers[2].skipped.is_some());
    }

    #[test]
    fn a_list_check_runs_its_lines_when_the_folder_isnt_there() {
        for (path, before) in [
            ("/bin", ""),
            ("/snap/bin/more:/bin", ""),
            ("/bin", "if x; then export PATH=\"/x:$PATH\"; fi\n"),
            ("/snap/bin", "export PATH=/bin\n"),
        ] {
            let layers = after_snapd(Some(path), before);
            let last = layers.last().unwrap();
            assert_eq!(last.skipped, None, "{path}");
            assert!(last.sure_to_run(), "{path}: {:?}", last.doubts);
        }
    }

    #[test]
    fn a_list_check_stays_a_doubt_when_it_cant_be_decided() {
        for (path, before) in [
            // The login's value, or a part added to it, not known.
            (None, ""),
            (Some("/snap/bin"), "export PATH=\"$PATH:$(x)\"\n"),
            // A line that may not run adds the folder, or takes it away.
            (
                Some("/bin"),
                "if x; then export PATH=\"$PATH:/snap/bin\"; fi\n",
            ),
            (Some("/snap/bin"), "if x; then export PATH=/bin; fi\n"),
            (Some("/bin"), "if x; then export PATH=/snap/bin; fi\n"),
            // The shell takes this for `/snap/bin`; saying it's there would be wrong.
            (Some("/opt/snap/bin"), ""),
        ] {
            let layers = after_snapd(path, before);
            let last = layers.last().unwrap();
            assert_eq!(last.skipped, None, "{path:?} {before}");
            assert!(
                last.doubts.contains(&Doubt::MayNotRun(Condition::If)),
                "{path:?} {before}"
            );
        }
    }

    #[test]
    fn a_list_only_a_line_that_may_not_run_sets_isnt_decided() {
        // As stock Ubuntu's `XDG_DATA_DIRS`: if the first line doesn't run, the value is one
        // set elsewhere, which may have the folder.
        let text = "if x; then export L=/usr/share; fi\n\
                    if test -n \"${L##*/s}\" && test -n \"${L##*/s:*}\"; then\n\
                    export L=\"$L:/s\"\nfi\n";
        let vars = assemble(&[shell_file("/a", text)], &home(), Shell::Interactive);
        let doubts = &layer_of(&vars, "L", 1).doubts;
        assert!(doubts.contains(&Doubt::MayNotRun(Condition::If)));
    }

    #[test]
    fn a_decided_branch_keeps_the_doubt_of_what_is_around_it() {
        // Inside a loop, the branch that runs still may not run; an `if` inside the
        // branch keeps its own doubt; inside the branch that doesn't run, all is skipped.
        let text = "for x in 1; do\n  if [ -d ~/bin ]; then export A=1; fi\ndone\n\
                    if [ -d ~/bin ]; then\n  if x; then export B=1; fi\nfi\n\
                    if [ -d ~/gone ]; then\n  if x; then export C=1; fi\nfi\n";
        let vars = assemble_looking(&[shell_file("~/.profile", text)]);
        assert_eq!(
            doubts_of(&vars, "A"),
            [vec![Doubt::MayNotRun(Condition::Loop)]]
        );
        assert_eq!(
            doubts_of(&vars, "B"),
            [vec![Doubt::MayNotRun(Condition::If)]]
        );
        assert_eq!(stacks(&vars)[2], "C ~/.profile:8=1~[skipped]");
    }

    #[test]
    fn a_branch_that_doesnt_run_neither_returns_nor_reads() {
        let profile = shell_file(
            "~/.profile",
            "if [ -d ~/gone ]; then\n  . ~/.extra\n  return\nfi\nexport AFTER=1\n",
        );
        let extra = shell_file("~/.extra", "export EXTRA=1\n");
        let profile = sourcing(
            profile,
            2,
            "~/.extra",
            "/home/u/.extra",
            Sourced::Followed,
            Some(extra),
        );
        let vars = assemble_looking(&[profile]);
        assert_eq!(
            stacks(&vars),
            ["EXTRA ~/.extra:1=1[skipped]", "AFTER ~/.profile:5=1"]
        );
    }

    #[test]
    fn the_interactive_check_is_decided_by_the_shell() {
        let bashrc = || {
            shell_file(
                "~/.bashrc",
                "export BEFORE=1\ncase $- in *i*) ;; *) return;; esac\nexport AFTER=1\n",
            )
        };
        let later = || shell_file("~/.later", "export SEEN=\"$AFTER\"\n");

        let vars = assemble(&[bashrc(), later()], &[], Shell::Interactive);
        assert_eq!(
            stacks(&vars),
            [
                "BEFORE ~/.bashrc:1=1",
                "AFTER ~/.bashrc:3=1",
                "SEEN ~/.later:1=1"
            ]
        );

        let vars = assemble(&[bashrc(), later()], &[], Shell::NonInteractive);
        assert_eq!(
            stacks(&vars),
            [
                "BEFORE ~/.bashrc:1=1",
                "AFTER ~/.bashrc:3=1[skipped]",
                "SEEN ~/.later:1=$AFTER~",
            ]
        );
        assert_eq!(
            layer_of(&vars, "AFTER", 0).skipped,
            Some(SkipReason::NotInteractive {
                at: at("~/.bashrc", 2)
            })
        );
    }

    #[test]
    fn a_return_makes_later_lines_uncertain_or_stops_the_file() {
        let files = [shell_file(
            "~/.bashrc",
            "[ -n \"$DONE\" ] && return\nexport MAYBE=1\nreturn\nexport NEVER=1\n",
        )];
        let vars = assemble(&files, &[], Shell::Interactive);
        assert_eq!(stacks(&vars), ["MAYBE ~/.bashrc:2=1~"]);
        assert_eq!(
            layer_of(&vars, "MAYBE", 0).doubts,
            [Doubt::AfterReturn {
                at: at("~/.bashrc", 1),
                condition: Condition::AndOr,
            }]
        );
    }

    #[test]
    fn a_return_reaches_the_files_read_after_it_with_its_place() {
        // im-config_wayland.sh: a `return` inside an `if`, then a file read in another
        // `if`. Line 1 of that file is in no `if` of its own: it mustn't say so.
        let launch = shell_file("/launch", "export PHASE=1\n");
        let wayland = sourcing(
            shell_file(
                "/wayland.sh",
                "if [ ! -r /x ]; then\n    return\nfi\nif [ -r /launch ]; then . /launch; fi\n",
            ),
            4,
            "/launch",
            "/launch",
            Sourced::Followed,
            Some(launch),
        );
        let vars = assemble(&[wayland], &[], Shell::Interactive);
        assert_eq!(
            layer_of(&vars, "PHASE", 0).doubts,
            [
                Doubt::ReadConditionally {
                    at: at("/wayland.sh", 4),
                    condition: Condition::If,
                },
                Doubt::AfterReturn {
                    at: at("/wayland.sh", 2),
                    condition: Condition::If,
                },
            ]
        );
    }

    #[test]
    fn what_a_skipped_file_reads_is_skipped_too() {
        let mut profile = sourcing(
            shell_file("~/.profile", ". ~/.bashrc\n"),
            1,
            "~/.bashrc",
            "~/.bashrc",
            Sourced::Followed,
            Some(shell_file("~/.bashrc", "export A=1\n")),
        );
        let reason = SkipReason::NotFirstExisting {
            read_instead: RawText::from("~/.bash_profile"),
            among: vec![],
        };
        profile.skipped = Some(reason.clone());
        let vars = assemble(&[profile], &[], Shell::Interactive);
        assert_eq!(layer_of(&vars, "A", 0).skipped, Some(reason));
    }

    #[test]
    fn a_source_with_no_entry_is_passed_over() {
        // /etc/profile's loop over /etc/profile.d: those files are listed on their own.
        let files = [shell_file(
            "/etc/profile",
            "for i in /etc/profile.d/*.sh; do . $i; done\nexport A=\"$HOME\"\n",
        )];
        let vars = assemble(&files, &home(), Shell::Interactive);
        assert!(layer_of(&vars, "A", 0).doubts.is_empty());
        assert_eq!(notes(&files), []);
    }

    /// A `/etc/profile.d` file, sorted by bash by the language setting.
    fn profile_d(name: &str, text: &str) -> StartupFile {
        let mut file = shell_file(&format!("/etc/profile.d/{name}"), text);
        file.by_language = true;
        file
    }

    #[test]
    fn values_that_depend_on_the_language_setting_are_doubted() {
        // `B.sh` comes before `a-b.sh` in bytes, after it in en_AU.UTF-8.
        let files = [
            profile_d("B.sh", "export X=from-b\nexport SAME=1\n"),
            profile_d("a-b.sh", "export X=from-ab\nexport SAME=1\n"),
            profile_d("c.sh", "export X=from-c\n"),
        ];
        let vars = assemble(&files, &[], Shell::Interactive);
        let involved = Doubt::OrderByLanguage(vec![
            RawText::from("/etc/profile.d/B.sh"),
            RawText::from("/etc/profile.d/a-b.sh"),
        ]);
        assert_eq!(
            layer_of(&vars, "X", 0).doubts,
            std::slice::from_ref(&involved)
        );
        assert_eq!(layer_of(&vars, "X", 1).doubts, [involved]);
        // c.sh sorts last in every language: its place is sure.
        assert!(layer_of(&vars, "X", 2).doubts.is_empty());
        // The same value either way: the order changes nothing.
        assert!(layer_of(&vars, "SAME", 0).doubts.is_empty());
    }

    #[test]
    fn only_files_sorted_by_language_count() {
        // ~/.profile always comes after profile.d, whatever its name.
        let files = [
            profile_d("B.sh", "export X=1\n"),
            shell_file("/home/u/.profile", "export X=2\n"),
        ];
        let vars = assemble(&files, &[], Shell::Interactive);
        assert!(layer_of(&vars, "X", 0).doubts.is_empty());
        assert!(layer_of(&vars, "X", 1).doubts.is_empty());
    }

    #[test]
    fn a_file_read_by_a_profile_d_file_takes_its_place() {
        let b = sourcing(
            profile_d("B.sh", ". /opt/b-env\n"),
            1,
            "/opt/b-env",
            "/opt/b-env",
            Sourced::Followed,
            Some(shell_file("/opt/b-env", "export X=from-b\n")),
        );
        let files = [b, profile_d("a-b.sh", "export X=from-ab\n")];
        let vars = assemble(&files, &[], Shell::Interactive);
        assert!(matches!(
            layer_of(&vars, "X", 0).doubts.as_slice(),
            [Doubt::OrderByLanguage(_)]
        ));
    }

    #[test]
    fn language_order_matters_only_when_the_orders_give_different_values() {
        // Stock Ubuntu's case: one file adds before PATH, the other after it.
        let files = [
            profile_d("B.sh", "export PATH=\"/b:$PATH\"\nexport X=\"/b:$X\"\n"),
            profile_d(
                "a-b.sh",
                "export PATH=\"$PATH:/ab\"\nexport X=\"/ab:$X\"\nexport Y=\"$Y:/y\"\n",
            ),
            profile_d("Bz.sh", "export Y=\"$Y:/y\"\n"),
        ];
        let start = [
            (RawText::from("PATH"), None),
            (RawText::from("X"), None),
            (RawText::from("Y"), None),
        ];
        let vars = assemble(&files, &start, Shell::Interactive);
        // An edit before and an edit after: either order gives the same PATH.
        assert_eq!(by_language(&vars, "PATH"), [false, false]);
        // Two different edits before: the order decides.
        assert_eq!(by_language(&vars, "X"), [true, true]);
        // The same edit after, twice: same result either way.
        assert_eq!(by_language(&vars, "Y"), [false, false]);
    }

    /// Whether each of `name`'s layers has `OrderByLanguage`.
    fn by_language(vars: &[Var], name: &str) -> Vec<bool> {
        doubts_of(vars, name)
            .iter()
            .map(|doubts| {
                doubts
                    .iter()
                    .any(|doubt| matches!(doubt, Doubt::OrderByLanguage(_)))
            })
            .collect()
    }

    #[test]
    fn a_replacement_or_a_double_use_still_depends_on_the_order() {
        let files = [
            profile_d("B.sh", "export P=\"/b:$P\"\nexport Q=\"$Q:$Q\"\n"),
            profile_d("a-b.sh", "export P=/ab\nexport Q=\"$Q:/q\"\n"),
        ];
        let start = [(RawText::from("P"), None), (RawText::from("Q"), None)];
        let vars = assemble(&files, &start, Shell::Interactive);
        for name in ["P", "Q"] {
            assert_eq!(by_language(&vars, name), [true, true], "{name}");
        }
    }

    #[test]
    fn branches_are_read_from_the_state_before_the_chain() {
        // byobu's shape: each branch adds to PATH, at most one runs.
        let files = [shell_file(
            "~/.profile",
            "if a; then\nPATH=\"$HOME/bin:$PATH\"\nelif b; then\nPATH=\"$HOME/bin:$PATH\"\n\
             else\ncase x in\ny) PATH=\"/y:$PATH\" ;;\n*) PATH=\"/z:$PATH\" ;;\nesac\nfi\n",
        )];
        let mut start = home();
        start.push((RawText::from("PATH"), Some(RawText::from("/usr/bin"))));
        let vars = assemble(&files, &start, Shell::Interactive);
        assert_eq!(
            stacks(&vars),
            [
                "PATH ~/.profile:2=/home/u/bin:/usr/bin~ ~/.profile:4=/home/u/bin:/usr/bin~ \
                 ~/.profile:7=/y:/usr/bin~ ~/.profile:8=/z:/usr/bin~"
            ]
        );
    }

    #[test]
    fn after_the_chain_a_use_takes_the_last_line_that_set_the_name() {
        let files = [shell_file(
            "~/.profile",
            "if a; then X=1; Y=1; else X=2; fi\nexport A=\"$X\" B=\"$Y\"\n",
        )];
        let vars = assemble(&files, &[], Shell::Interactive);
        assert_eq!(stacks(&vars), ["A ~/.profile:2=2~", "B ~/.profile:2=1~"]);
        assert_eq!(
            layer_of(&vars, "A", 0).doubts,
            [Doubt::FromOtherLines(vec![at("~/.profile", 1)])]
        );
    }

    #[test]
    fn export_after_branches_shows_each_alternative() {
        let files = [shell_file(
            "~/.profile",
            "if a; then\nEDITOR=vim\nelif b; then\n:\nelse\nEDITOR=nano\nfi\nexport EDITOR\n",
        )];
        let vars = assemble(&files, &[], Shell::Interactive);
        assert_eq!(
            stacks(&vars),
            ["EDITOR ~/.profile:8=vim~ ~/.profile:8=nano~"]
        );
        let if_doubt = vec![Doubt::MayNotRun(Condition::If)];
        assert_eq!(doubts_of(&vars, "EDITOR"), [if_doubt.clone(), if_doubt]);
    }

    #[test]
    fn export_after_nested_branches_shows_each_alternative() {
        let files = [shell_file(
            "~/.profile",
            "if a; then\nif b; then E=1; else E=2; fi\nelse\nE=3\nfi\nexport E\n",
        )];
        let vars = assemble(&files, &[], Shell::Interactive);
        assert_eq!(
            stacks(&vars),
            ["E ~/.profile:6=1~ ~/.profile:6=2~ ~/.profile:6=3~"]
        );
    }

    #[test]
    fn worth_knowing_keeps_what_isnt_said_elsewhere_once() {
        let about = |note: FileNote| Note::File {
            file: RawText::from("~/.bashrc"),
            note,
        };
        let line = |note: LineNote| about(FileNote::Line { line: 3, note });
        let reads = |outcome: Sourced| {
            line(LineNote::ReadsAnotherFile {
                path: RawText::from("/x"),
                outcome,
            })
        };
        let error = crate::model::OsError {
            kind: crate::model::OsErrorKind::PermissionDenied,
            message: "Permission denied".into(),
        };
        let ignored = line(LineNote::Ignored {
            problem: LineProblem::UnclosedQuote,
            consequence: Consequence::RestOfFileLeftOut,
        });
        let folder = Note::FolderNotReadable {
            folder: RawText::from("/etc/profile.d"),
            error: error.clone(),
        };
        let kept = worth_knowing(vec![
            folder.clone(),
            reads(Sourced::Followed),
            reads(Sourced::NotThere),
            reads(Sourced::SetsNothing),
            reads(Sourced::PathNotKnown),
            about(FileNote::NotReadable { error }),
            ignored.clone(),
            // The same file, read a second time.
            ignored.clone(),
        ]);
        assert_eq!(kept, [folder, ignored]);
    }

    #[test]
    fn notes_name_their_file_and_include_the_files_read() {
        let mut bashrc = shell_file("~/.bashrc", "");
        bashrc.parsed.notes.push(FileNote::PamEnvConfSettings);
        let profile = sourcing(
            shell_file("~/.profile", ". ~/.bashrc\n"),
            1,
            "~/.bashrc",
            "~/.bashrc",
            Sourced::Followed,
            Some(bashrc),
        );
        assert_eq!(
            notes(&[profile]),
            [
                Note::File {
                    file: RawText::from("~/.profile"),
                    note: FileNote::Line {
                        line: 1,
                        note: LineNote::ReadsAnotherFile {
                            path: RawText::from("~/.bashrc"),
                            outcome: Sourced::Followed,
                        },
                    },
                },
                Note::File {
                    file: RawText::from("~/.bashrc"),
                    note: FileNote::PamEnvConfSettings,
                },
            ]
        );
    }

    #[test]
    fn the_login_comes_first_in_a_stack_and_adds_no_problem_of_its_own() {
        let name = |name: &str| RawText::from(name);
        let line = Layer {
            origin: Origin::Profile,
            location: Some(Location {
                file: name("/home/u/.profile"),
                line: Some(9),
            }),
            via: Vec::new(),
            value: Some(name("/home/u/bin:$PATH")),
            provenance: Provenance::Parsed,
            doubts: vec![Doubt::PartlyKnown(vec![Unknown::FromLogin(name("PATH"))])],
            skipped: None,
            effect: Effect::Adds {
                before: name("/home/u/bin:"),
                after: name(""),
            },
        };
        let vars = with_login(
            vec![Var::new(name("PATH"), vec![line])],
            &[(name("USER"), Some(name("u"))), (name("PATH"), None)],
        );
        let path = &vars[0];
        assert_eq!(path.layers.len(), 2);
        // The line adds to the login's value, so that is kept, and the entry is the login's.
        assert_eq!(path.role(0), crate::model::Role::AddedTo);
        let entries = crate::lists::entries(path).unwrap();
        assert_eq!((entries[0].added_by, entries[0].unknown), (1, false));
        assert_eq!((entries[1].added_by, entries[1].unknown), (0, true));
        // A name no file sets gets its own variable, exact when the value is known.
        assert_eq!(vars[1].resolved(), Some(&name("u")));
        assert!(!vars[1].layers[0].has_doubts());
        assert!(crate::lists::list_problems(&vars, b"/home/u").is_empty());
    }
}
