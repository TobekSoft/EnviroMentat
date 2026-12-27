//! The flat view: what a context gets, one row per variable (spec §10, §14 M4), with the
//! status line's facts. For now the one context that works: what the startup files give, as
//! a login shell reads them.

use std::ffi::OsStr;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use enviromentat_collect_local::startup::{self, Places};
use enviromentat_collect_local::system::system_info;
use enviromentat_core::RawText;
use enviromentat_core::lists::OnDisk;
use enviromentat_core::model::{
    Context, Host, NotChecked, NotShown, Note, Source, SystemInfo, UserMode, Var,
};
use enviromentat_core::problems::{Grade, ProblemKind};
use enviromentat_core::server::ServerName;
use enviromentat_core::startup::stack::{self, Shell};
use enviromentat_words as words;

use crate::{
    FORMAT, ListEntry, Part, ProblemEntry, Reveal, SetBy, Setting, Since, StackLayer, Value,
    Worded, file_of, list_entries, problems_of, set_by, stack_of, tilde,
};

/// What a front end asks for (spec §4, guard 3: requests are named actions).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub context: Context,
    /// Which values that may be secret to include.
    pub reveal: Reveal,
    /// Search: rows whose name, or shown value, holds this text, ignoring ASCII case.
    pub filter: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlatView {
    pub format: u32,
    /// Which view this is, for a reader of the JSON: always "flat".
    pub view: String,
    /// Whose view, where, of what (spec §3), and what it shows, as a heading.
    pub context: Worded<Context>,
    /// When it was read, in seconds since 1970-01-01 UTC: a front end shows it in local
    /// time.
    pub captured_at: u64,
    /// The status line's facts (spec §10)...
    pub system: SystemInfo,
    /// ...and their words, with "not detected" where a fact wasn't found.
    pub status: Status,
    /// What the view leaves out, said plainly.
    pub not_shown: Vec<Worded<NotShown>>,
    /// The search the view was asked for, if any.
    pub filter: Option<String>,
    /// Every variable, sorted by name ignoring case, so names that differ only in case sit
    /// together. With a search, rows that don't match are still here, marked.
    pub rows: Vec<Row>,
    /// After a refresh, names that were there at the last capture and aren't now.
    pub gone: Vec<Worded<RawText>>,
    /// Worth knowing about the files read (a line ignored, a folder that couldn't be read;
    /// spec §10).
    pub notes: Vec<Worded<Note>>,
    /// Problems with the setup: likely mistakes first (spec §10).
    pub problems: Vec<ProblemEntry>,
    /// The files the shell reads that the app didn't (spec §10, What wasn't checked).
    pub files_not_checked: Vec<NotCheckedEntry>,
    /// After a refresh, problems found at the last capture and not now.
    pub fixed: Vec<ProblemEntry>,
    /// After a refresh, who sees a change and who doesn't yet (spec §10).
    pub who_sees_changes: Option<Worded<WhoSeesChanges>>,
}

impl FlatView {
    /// The view with a search on, by the same rule as one asked for with it.
    pub fn search(mut self, filter: Option<String>) -> Self {
        for row in &mut self.rows {
            row.matches = matches(&row.name, &row.setting.value, filter.as_deref());
        }
        self.filter = filter;
        self
    }

    /// The view as one of `server`, which made it and calls itself this computer (spec §7.4).
    pub fn on_server(mut self, server: &ServerName) -> Self {
        self.context.fact.host = crate::ssh_host(server);
        self.context.words = words::context(&self.context.fact);
        self.status.host = words::host(&self.context.fact.host);
        // An SSH login is a login shell: nothing of a desktop is left out.
        self.not_shown = vec![Worded {
            fact: NotShown::NothingForSsh,
            words: words::not_shown(NotShown::NothingForSsh),
        }];
        self
    }
}

/// Who sees a change to the files a view reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhoSeesChanges {
    /// `~/.bashrc`: terminals opened from now on. The other files: terminals and apps after
    /// the next login (spec §12). What is already open: never.
    BashrcAtOnceOthersAfterLogin,
}

/// The status line's words (spec §10): each fact, or "not detected".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub distro: String,
    pub init: String,
    pub shell: String,
    pub session_type: String,
    pub host: String,
    pub user: String,
    /// Whose rules the startup files were read with, and how they were checked: "Linux
    /// Mint's rules, checked on a real machine" (spec §3).
    pub rules: Option<String>,
    /// Only when the rules weren't checked for this release: "not checked for 27", which
    /// the status line shows after the distro (spec §10).
    pub not_checked: Option<String>,
    /// The problems by grade, and as words: "2 likely mistakes · 1 worth a look".
    pub likely_mistakes: usize,
    pub worth_a_look: usize,
    /// Files the shell reads that the app didn't, so problems in them aren't found.
    pub files_not_checked: usize,
    pub problems: String,
}

/// A file the shell reads that the app didn't, with every way it is reached, each as
/// words: "/etc/bash.bashrc:12 → /usr/share/bash-completion/bash_completion:2281".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotCheckedEntry {
    pub file: Worded<NotChecked>,
    pub reached: Vec<String>,
}

/// One variable, as this context gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub name: RawText,
    /// The deciding line's value (or the mask, or unset), and why it may be wrong.
    pub setting: Setting,
    /// Said beside the value when it may not be set at all: "only if line 36 runs" (spec
    /// §10, Values in words).
    pub only_if: Option<String>,
    /// Where the value comes from: "~/.profile:31", or "the login".
    pub set_by: Worded<SetBy>,
    /// How many lines set it in this context, the deciding one included; the login isn't
    /// a line.
    pub times_set: usize,
    /// The others, as words after `set_by`: "and 1 more line".
    pub more_lines: Option<String>,
    /// The problems this variable is part of, as places in the view's `problems`.
    pub problems: Vec<usize>,
    /// The login if it sets it, then every line that does, in reading order (spec §10's
    /// stack).
    pub stack: Vec<StackLayer>,
    /// A list's entries (`PATH`), each with its line and its ✓/✗ (spec §10); `None` when
    /// the variable isn't a list, or its value isn't shown.
    pub entries: Option<Vec<ListEntry>>,
    /// Whether the row matches the search (always, without one).
    pub matches: bool,
    /// After a refresh, how it compares with the last capture.
    pub change: Option<Worded<Change>>,
}

/// How a row compares with the last capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    New,
    Changed,
    Same,
    /// The value is hidden on one side or both, so a change to it can't be seen.
    NotCompared,
}

/// Why a view can't be built for a context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsupported {
    /// Not built yet: only the startup files, as you, on this computer (M4).
    Context(Context),
}

/// The flat view asked for, read from this machine (under `places`). `session_type` is
/// `XDG_SESSION_TYPE` as the caller found it.
pub fn flat(
    places: &Places,
    session_type: Option<&OsStr>,
    request: &Request,
) -> Result<FlatView, Unsupported> {
    let context = &request.context;
    let supported = context.host == Host::Local
        && context.user == UserMode::Current
        && context.source == Source::Terminal;
    if !supported {
        return Err(Unsupported::Context(context.clone()));
    }
    let mut start = startup::inherited(places);
    // `PATH` as the login leaves it, when a line in a file says (spec §10, The whole of
    // `PATH`): then the lines that add to it start from its real folders.
    let login_path = startup::login_path(places);
    if let Some(layer) = &login_path {
        for (name, value) in &mut start {
            if name.as_bytes() == b"PATH" {
                *value = layer.value.clone();
            }
        }
    }
    let group = startup::login_shell(places);
    // A terminal's login shell (`bash -il`) is interactive. Folder checks are decided by
    // looking, as the list's ✓/✗ are (spec §7.2).
    let folders = |path: &RawText| places.on_disk(path);
    let vars = stack::assemble_beside(
        &group.files,
        &start,
        &stack::Elsewhere::new(),
        Shell::Interactive,
        Some(&folders),
    );
    let mut vars = stack::with_login(vars, &startup::set_by_every_login(places));
    // That line takes the place of "the login", which `with_login` puts first.
    if let Some(layer) = login_path
        && let Some(path) = vars.iter_mut().find(|var| var.name.as_bytes() == b"PATH")
    {
        path.layers[0] = layer;
    }
    // Notes about the group, then each file's, saying which file they're about; only what
    // isn't said elsewhere (spec §10, Worth knowing).
    let mut notes = group.notes.clone();
    notes.extend(stack::notes(&group.files));
    let notes = stack::worth_knowing(notes);
    let not_checked = stack::not_checked(&group.files);
    // A clock before 1970 would be a broken machine: then 0, rather than failing.
    let captured_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0);
    let system = system_info(places, session_type);
    let read = WhatWasRead {
        vars: &vars,
        notes: &notes,
        not_checked: &not_checked,
    };
    Ok(build(
        request,
        read,
        system,
        captured_at,
        &places.home,
        &|entry| places.on_disk(entry),
    ))
}

/// What was read for a view: the variables, the notes about the files, and the files
/// the shell reads that the app didn't (spec §10).
#[derive(Clone, Copy)]
pub struct WhatWasRead<'a> {
    pub vars: &'a [Var],
    pub notes: &'a [Note],
    pub not_checked: &'a [NotChecked],
}

impl<'a> WhatWasRead<'a> {
    /// Only `vars`: no notes, every file checked.
    pub fn vars(vars: &'a [Var]) -> Self {
        WhatWasRead {
            vars,
            notes: &[],
            not_checked: &[],
        }
    }
}

/// The view of `read.vars`, the variables of the context asked for. `home`: the account's
/// home folder (list duplicates from the system's own files aren't counted). `on_disk`:
/// what is at a list entry's path, as the collector finds it.
pub fn build(
    request: &Request,
    read: WhatWasRead,
    system: SystemInfo,
    captured_at: u64,
    home: &Path,
    on_disk: &dyn Fn(&RawText) -> OnDisk,
) -> FlatView {
    let WhatWasRead {
        vars,
        notes,
        not_checked,
    } = read;
    let problems = problems_of(vars, home);
    let mut rows: Vec<Row> = vars
        .iter()
        .filter_map(|var| {
            // `?` inside `filter_map`'s closure: no deciding line, no row. A variable only
            // skipped files set isn't something this context gets.
            let winner = var.winner()?;
            let set_by = set_by(winner, home)?;
            let file = file_of(winner.location.as_ref());
            let setting = Setting::of(var, winner, &file, &request.reveal, home);
            // Lines only: the login isn't one. A line read again is still one line.
            let mut others = Vec::new();
            for layer in var.shadowed() {
                if layer.location.is_some()
                    && layer.location != winner.location
                    && !others.contains(&&layer.location)
                {
                    others.push(&layer.location);
                }
            }
            let more = others.len();
            let in_problems = problems
                .iter()
                .enumerate()
                .filter(|(_, problem)| problem.fact.kind.names().contains(&&var.name))
                .map(|(index, _)| index)
                .collect();
            Some(Row {
                matches: matches(&var.name, &setting.value, request.filter.as_deref()),
                name: var.name.clone(),
                setting,
                only_if: words::only_if(
                    &winner.doubts,
                    winner.location.as_ref().and_then(|at| at.line),
                ),
                set_by,
                times_set: more + usize::from(winner.location.is_some()),
                more_lines: words::more_lines(more),
                problems: in_problems,
                stack: stack_of(var, &request.reveal, home),
                entries: list_entries(var, &request.reveal, home, on_disk),
                change: None,
            })
        })
        .collect();
    // `sort_by_cached_key` works out each key once; ties (`Path`, `PATH`) fall back to
    // the bytes, so the order is the same every time.
    rows.sort_by_cached_key(|row| {
        let bytes = row.name.as_bytes();
        (bytes.to_ascii_lowercase(), bytes.to_vec())
    });
    let not_shown = NotShown::InheritedFromDesktopAndLogin;
    FlatView {
        format: FORMAT,
        view: "flat".to_string(),
        context: Worded {
            words: words::context(&request.context),
            fact: request.context.clone(),
        },
        captured_at,
        status: status(&system, &request.context, &problems, not_checked.len()),
        system,
        not_shown: vec![Worded {
            fact: not_shown,
            words: words::not_shown(not_shown),
        }],
        filter: request.filter.clone(),
        rows,
        gone: Vec::new(),
        notes: notes
            .iter()
            .map(|note| Worded {
                fact: note.clone(),
                words: tilde(words::note(note), home),
            })
            .collect(),
        problems,
        files_not_checked: not_checked
            .iter()
            .map(|file| NotCheckedEntry {
                file: Worded {
                    fact: file.clone(),
                    words: tilde(words::file_not_checked(file), home),
                },
                reached: file
                    .reached
                    .iter()
                    .map(|way| tilde(words::reached(way), home))
                    .collect(),
            })
            .collect(),
        fixed: Vec::new(),
        who_sees_changes: None,
    }
}

/// Whether a row matches the search: its name, or its value as the row shows it, holds
/// `filter`, ignoring ASCII case. An unknown part matches by its words, not by what the line
/// has there, which the row doesn't show; a hidden value never matches, or the search would
/// give it away.
pub(crate) fn matches(name: &RawText, value: &Value, filter: Option<&str>) -> bool {
    let Some(filter) = filter else {
        return true;
    };
    let needle = filter.as_bytes().to_ascii_lowercase();
    let holds = |bytes: &[u8]| {
        needle.is_empty()
            || bytes
                .to_ascii_lowercase()
                .windows(needle.len())
                .any(|window| window == needle)
    };
    holds(name.as_bytes())
        || match value {
            Value::Set { parts, .. } => {
                let shown: Vec<u8> = parts
                    .iter()
                    .flat_map(|part| match part {
                        Part::Known(text) => text.as_bytes(),
                        Part::Unknown(unknown) => unknown.words.as_bytes(),
                    })
                    .copied()
                    .collect();
                holds(&shown)
            }
            Value::Unset | Value::Masked => false,
        }
}

/// The status line's words.
fn status(
    system: &SystemInfo,
    context: &Context,
    problems: &[ProblemEntry],
    files_not_checked: usize,
) -> Status {
    let or_not_detected = |fact: &Option<String>| fact.clone().unwrap_or_else(words::not_detected);
    let count = |grade: Grade| {
        problems
            .iter()
            .filter(|problem| problem.grade.fact == grade)
            .count()
    };
    let likely_mistakes = count(Grade::LikelyMistake);
    let worth_a_look = count(Grade::WorthALook);
    Status {
        distro: or_not_detected(&system.distro),
        init: or_not_detected(&system.init),
        shell: or_not_detected(&system.shell),
        session_type: or_not_detected(&system.session_type),
        host: words::host(&context.host),
        user: words::user(&context.user),
        rules: system.rules.as_ref().map(words::rules),
        not_checked: system.rules.as_ref().and_then(words::not_checked),
        likely_mistakes,
        worth_a_look,
        files_not_checked,
        problems: words::problem_count(likely_mistakes, worth_a_look, files_not_checked, " · "),
    }
}

/// `current`, marked against `previous`, the last capture (spec §10, Refresh): each row
/// new, changed, the same, or not compared; names gone; each problem new or still there,
/// and the ones fixed.
/// Refused when `previous` is of another context: every row would read as changed.
pub fn refresh(previous: &FlatView, mut current: FlatView) -> Result<FlatView, NotAPreviousView> {
    if previous.context.fact != current.context.fact {
        return Err(NotAPreviousView::OtherContext);
    }
    let change = |change: Change| {
        let id = match change {
            Change::New => "change-new",
            Change::Changed => "change-changed",
            Change::Same => "change-same",
            Change::NotCompared => "change-not-compared",
        };
        Some(Worded {
            fact: change,
            words: words::label(id),
        })
    };
    for row in &mut current.rows {
        let before = previous.rows.iter().find(|old| old.name == row.name);
        row.change = match before {
            None => change(Change::New),
            Some(old) => change(compare(&old.setting.value, &row.setting.value)),
        };
    }
    current.gone = previous
        .rows
        .iter()
        .filter(|old| !current.rows.iter().any(|row| row.name == old.name))
        .map(|old| Worded {
            fact: old.name.clone(),
            words: words::label("change-gone"),
        })
        .collect();

    let kinds = |problems: &[ProblemEntry]| -> Vec<ProblemKind> {
        problems.iter().map(|p| p.fact.kind.clone()).collect()
    };
    let before = kinds(&previous.problems);
    let now = kinds(&current.problems);
    for problem in &mut current.problems {
        let since = if before.contains(&problem.fact.kind) {
            (Since::Still, "problem-still")
        } else {
            (Since::New, "problem-new")
        };
        problem.since = Some(Worded {
            fact: since.0,
            words: words::label(since.1),
        });
    }
    current.fixed = previous
        .problems
        .iter()
        .filter(|old| !now.contains(&old.fact.kind))
        .cloned()
        .map(|mut old| {
            old.since = None;
            old
        })
        .collect();
    current.who_sees_changes = Some(Worded {
        fact: WhoSeesChanges::BashrcAtOnceOthersAfterLogin,
        words: words::label("who-sees-changes"),
    });
    Ok(current)
}

/// How a value compares with its value at the last capture.
fn compare(before: &Value, now: &Value) -> Change {
    match (before, now) {
        (Value::Masked, _) | (_, Value::Masked) => Change::NotCompared,
        (Value::Set { value: a, .. }, Value::Set { value: b, .. }) if a == b => Change::Same,
        (Value::Unset, Value::Unset) => Change::Same,
        _ => Change::Changed,
    }
}

/// Why a saved view can't be used as the last capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotAPreviousView {
    /// Not JSON, or not a view's shape; the parser's message.
    Unreadable(String),
    /// A different view ("startup-files").
    WrongView(String),
    /// A format this version doesn't know (spec §4: refused, not half-understood).
    UnknownFormat(u32),
    /// A view of another context.
    OtherContext,
}

/// Reads a saved flat view (its JSON) for use as the last capture.
pub fn read_previous(json: &str) -> Result<FlatView, NotAPreviousView> {
    // Checked in two steps, so a newer format says so instead of failing to parse.
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| NotAPreviousView::Unreadable(e.to_string()))?;
    let format = value.get("format").and_then(|f| f.as_u64()).unwrap_or(0);
    if format != u64::from(FORMAT) {
        return Err(NotAPreviousView::UnknownFormat(
            u32::try_from(format).unwrap_or(u32::MAX),
        ));
    }
    let view = value.get("view").and_then(|v| v.as_str()).unwrap_or("");
    if view != "flat" {
        return Err(NotAPreviousView::WrongView(view.to_string()));
    }
    serde_json::from_value(value).map_err(|e| NotAPreviousView::Unreadable(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Value;
    use enviromentat_core::model::{
        Condition, Doubt, Layer, Location, Origin, Provenance, Role, SkipReason,
    };

    fn terminal() -> Context {
        Context {
            host: Host::Local,
            user: UserMode::Current,
            source: Source::Terminal,
        }
    }

    fn layer(file: &str, line: u32, value: Option<&str>) -> Layer {
        Layer {
            origin: Origin::Profile,
            location: Some(Location {
                file: RawText::from(file),
                line: Some(line),
            }),
            via: Vec::new(),
            value: value.map(RawText::from),
            provenance: Provenance::Parsed,
            doubts: vec![],
            skipped: None,
            effect: enviromentat_core::model::Effect::Replaces,
        }
    }

    fn request(filter: Option<&str>) -> Request {
        Request {
            context: terminal(),
            reveal: Reveal::None,
            filter: filter.map(str::to_string),
        }
    }

    fn view_of(vars: &[Var]) -> FlatView {
        build(
            &request(None),
            WhatWasRead::vars(vars),
            SystemInfo::default(),
            0,
            Path::new("/home/u"),
            &only_usr_bin,
        )
    }

    fn rows(vars: &[Var]) -> Vec<Row> {
        view_of(vars).rows
    }

    fn var(name: &str, value: Option<&str>) -> Var {
        Var::new(RawText::from(name), vec![layer("/f", 1, value)])
    }

    fn names(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| row.name.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_last_line_read_decides() {
        let mut skipped = layer("~/.profile", 1, Some("nano"));
        skipped.skipped = Some(SkipReason::TurnedOff);
        let mut guessed = layer("~/.bash_profile", 3, Some("vim"));
        guessed.doubts = vec![Doubt::MayNotRun(Condition::If)];
        let vars = [Var::new(
            RawText::from("EDITOR"),
            vec![layer("/etc/profile", 2, Some("vi")), guessed, skipped],
        )];
        let rows = rows(&vars);
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert!(matches!(
            &row.setting.value,
            Value::Set { value, .. } if *value == RawText::from("vim")
        ));
        assert_eq!(row.set_by.words, "~/.bash_profile:3");
        assert_eq!(row.only_if.as_deref(), Some("only if line 3 runs"));
        // The skipped file's line doesn't count.
        assert_eq!(row.times_set, 2);
        assert_eq!(row.more_lines.as_deref(), Some("and 1 more line"));
        assert_eq!(row.setting.doubts[0].fact, Doubt::MayNotRun(Condition::If));
    }

    /// Stock Ubuntu's byobu reads `~/.profile` again, up to five times.
    #[test]
    fn a_line_read_again_counts_once() {
        let line = || layer("~/.profile", 29, Some("vim"));
        let other = || layer("~/.profile", 28, Some("vi"));
        let once = Var::new(RawText::from("EDITOR"), vec![line(), line(), line()]);
        let two = Var::new(
            RawText::from("VISUAL"),
            vec![other(), line(), other(), line()],
        );
        let rows = rows(&[once, two]);
        assert_eq!((rows[0].times_set, &rows[0].more_lines), (1, &None));
        assert_eq!(rows[0].stack.len(), 3);
        assert_eq!(rows[1].times_set, 2);
        assert_eq!(rows[1].more_lines.as_deref(), Some("and 1 more line"));
    }

    #[test]
    fn names_only_skipped_files_set_have_no_row() {
        let mut skipped = layer("~/.profile", 1, Some("1"));
        skipped.skipped = Some(SkipReason::TurnedOff);
        let vars = [Var::new(RawText::from("ONLY_SKIPPED"), vec![skipped])];
        assert!(rows(&vars).is_empty());
    }

    #[test]
    fn an_unset_keeps_its_row() {
        let vars = [Var::new(
            RawText::from("GONE"),
            vec![
                layer("/etc/profile", 1, Some("x")),
                layer("~/.profile", 4, None),
            ],
        )];
        assert_eq!(rows(&vars)[0].setting.value, Value::Unset);
    }

    #[test]
    fn sorted_ignoring_case_with_twins_together() {
        let var = |name: &str| Var::new(RawText::from(name), vec![layer("/f", 1, Some("v"))]);
        let vars = [var("PATH"), var("editor"), var("Path"), var("LANG")];
        assert_eq!(names(&rows(&vars)), ["editor", "LANG", "PATH", "Path"]);
    }

    #[test]
    fn a_secret_is_masked_and_not_in_the_json() {
        let vars = [Var::new(
            RawText::from("GH_TOKEN"),
            vec![layer("/f", 1, Some("fixture-secret"))],
        )];
        let view = view_of(&vars);
        assert!(view.rows[0].setting.sensitive);
        assert_eq!(view.rows[0].setting.value, Value::Masked);
        let json = serde_json::to_string(&view).unwrap();
        assert!(!json.contains("fixture-secret"), "{json}");
    }

    #[test]
    fn says_what_it_leaves_out() {
        let view = view_of(&[]);
        assert_eq!(
            view.not_shown[0].fact,
            NotShown::InheritedFromDesktopAndLogin
        );
        assert_eq!(view.view, "flat");
        assert_eq!(view.format, FORMAT);
    }

    #[test]
    fn rows_point_to_their_problems() {
        // An absolute folder, so `PATH` has no list problem of its own.
        let var = |name: &str| Var::new(RawText::from(name), vec![layer("/f", 1, Some("/v"))]);
        let vars = [var("PATH"), var("Path"), var("A-B"), var("EDITOR")];
        let view = view_of(&vars);
        // Likely mistakes first: the twin, then the name bash can't use.
        assert_eq!(view.problems.len(), 2);
        assert_eq!(
            view.problems[0].grade.fact,
            enviromentat_core::problems::Grade::LikelyMistake
        );
        let problems_of = |name: &str| {
            let row = view.rows.iter().find(|row| row.name == RawText::from(name));
            row.unwrap().problems.clone()
        };
        assert_eq!(problems_of("Path"), [0]);
        assert_eq!(problems_of("A-B"), [1]);
        assert_eq!(problems_of("PATH"), Vec::<usize>::new());
        assert_eq!(view.problems[0].at[0].words, "/f:1");
    }

    #[test]
    fn other_contexts_are_not_built_yet() {
        // Nothing is read for another context, so a root that doesn't exist will do.
        let ubuntu = enviromentat_collect_local::platform::built_in()
            .into_iter()
            .find(|p| p.id == "ubuntu")
            .unwrap();
        let places = Places::with_platform("/nonexistent-root".into(), "/home/u".into(), ubuntu);
        let desktop = Context {
            source: Source::Desktop,
            ..terminal()
        };
        let asked = Request {
            context: desktop.clone(),
            ..request(None)
        };
        assert_eq!(
            flat(&places, None, &asked),
            Err(Unsupported::Context(desktop))
        );
    }

    #[test]
    fn search_marks_rows_by_name_or_shown_value() {
        let vars = [
            var("EDITOR", Some("vim")),
            var("PAGER", Some("less")),
            var("GH_TOKEN", Some("vim-secret")),
        ];
        let view = build(
            &request(Some("VIM")),
            WhatWasRead::vars(&vars),
            SystemInfo::default(),
            0,
            Path::new("/home/u"),
            &only_usr_bin,
        );
        let matching: Vec<String> = view
            .rows
            .iter()
            .filter(|row| row.matches)
            .map(|row| row.name.to_string_lossy().into_owned())
            .collect();
        // GH_TOKEN's hidden value holds "vim", but a search never gives it away.
        assert_eq!(matching, ["EDITOR"]);
        assert_eq!(view.rows.len(), 3, "rows that don't match stay, marked");
        let by_name = build(
            &request(Some("pag")),
            WhatWasRead::vars(&vars),
            SystemInfo::default(),
            0,
            Path::new("/home/u"),
            &only_usr_bin,
        );
        assert!(
            by_name
                .rows
                .iter()
                .any(|row| row.matches && row.name == RawText::from("PAGER"))
        );
    }

    #[test]
    fn a_part_that_isnt_known_is_said_in_its_place() {
        use enviromentat_core::model::Unknown;
        let from_login = Unknown::FromLogin(RawText::from("PATH"));
        let mut line = layer("/home/u/.profile", 21, Some("/home/u/bin:$PATH"));
        line.doubts = vec![Doubt::PartlyKnown(vec![from_login.clone()])];
        let vars = [Var::new(RawText::from("PATH"), vec![line])];
        let row = &rows(&vars)[0];
        let Value::Set { parts, .. } = &row.setting.value else {
            panic!("{:?}", row.setting.value);
        };
        assert_eq!(
            parts,
            &[
                // The value keeps the full path; only places are written with `~`.
                Part::Known(RawText::from("/home/u/bin:")),
                Part::Unknown(Worded {
                    fact: from_login,
                    words: "from the login".to_string(),
                }),
            ]
        );
        assert_eq!(row.set_by.words, "~/.profile:21");
        assert_eq!(row.only_if, None);
        // A search finds what the row shows, not what the line has in its place.
        let found = |filter: &str| {
            let request = request(Some(filter));
            let read = WhatWasRead::vars(&vars);
            let system = SystemInfo::default();
            build(
                &request,
                read,
                system,
                0,
                Path::new("/home/u"),
                &only_usr_bin,
            )
            .rows[0]
                .matches
        };
        assert!(found("the login"));
        assert!(!found("$PATH"));
    }

    #[test]
    fn the_status_line_says_what_it_found() {
        let system = SystemInfo {
            distro: Some("Test Linux 1".to_string()),
            init: Some("systemd".to_string()),
            ..SystemInfo::default()
        };
        let vars = [var("PATH", Some("/bin")), var("Path", Some("/opt"))];
        let view = build(
            &request(None),
            WhatWasRead::vars(&vars),
            system,
            1_765_000_000,
            Path::new("/home/u"),
            &only_usr_bin,
        );
        assert_eq!(view.status.distro, "Test Linux 1");
        assert_eq!(view.status.shell, "not detected");
        assert_eq!(view.status.host, "this computer");
        assert_eq!(view.status.likely_mistakes, 1);
        assert_eq!(view.status.problems, "1 likely mistake");
        assert_eq!(view.captured_at, 1_765_000_000);
        assert_eq!(
            view.context.words,
            "Your settings, and where each comes from"
        );
    }

    #[test]
    fn refresh_marks_what_changed() {
        let before = view_of(&[
            var("A", Some("1")),
            var("B", Some("1")),
            var("GONE", Some("1")),
            var("GH_TOKEN", Some("x")),
            var("Path", Some("/opt")),
        ]);
        let now = view_of(&[
            var("A", Some("1")),
            var("B", Some("2")),
            var("NEW", Some("1")),
            var("GH_TOKEN", Some("y")),
            var("Tz", Some("UTC")),
        ]);
        let marked = refresh(&before, now).unwrap();
        let change = |name: &str| {
            let row = marked
                .rows
                .iter()
                .find(|row| row.name == RawText::from(name));
            row.unwrap().change.as_ref().unwrap().fact
        };
        assert_eq!(change("A"), Change::Same);
        assert_eq!(change("B"), Change::Changed);
        assert_eq!(change("NEW"), Change::New);
        // Hidden on both sides: said, not guessed.
        assert_eq!(change("GH_TOKEN"), Change::NotCompared);
        assert_eq!(marked.gone.len(), 2);
        assert!(
            marked
                .gone
                .iter()
                .any(|gone| gone.fact == RawText::from("GONE"))
        );
        // The `Path` twin is fixed; the `Tz` twin is new.
        assert_eq!(marked.fixed.len(), 1);
        assert_eq!(marked.problems[0].since.as_ref().unwrap().fact, Since::New);
        assert_eq!(
            marked.who_sees_changes.map(|who| who.fact),
            Some(WhoSeesChanges::BashrcAtOnceOthersAfterLogin)
        );
    }

    #[test]
    fn refresh_refuses_another_context() {
        let before = view_of(&[]);
        let mut now = view_of(&[]);
        now.context.fact.source = Source::Desktop;
        assert_eq!(refresh(&before, now), Err(NotAPreviousView::OtherContext));
    }

    #[test]
    fn a_saved_view_reads_back_as_the_last_capture() {
        let view = view_of(&[var("A", Some("1"))]);
        let json = serde_json::to_string(&view).unwrap();
        assert_eq!(read_previous(&json), Ok(view));
        let newer = json.replacen("\"format\":1", "\"format\":99", 1);
        assert_eq!(
            read_previous(&newer),
            Err(NotAPreviousView::UnknownFormat(99))
        );
        let files = r#"{"format":1,"view":"startup-files"}"#;
        assert_eq!(
            read_previous(files),
            Err(NotAPreviousView::WrongView("startup-files".to_string()))
        );
        assert!(matches!(
            read_previous("not json"),
            Err(NotAPreviousView::Unreadable(_))
        ));
    }

    /// Only `/usr/bin` is there, as the collector would find it.
    fn only_usr_bin(entry: &RawText) -> OnDisk {
        if *entry == RawText::from("/usr/bin") {
            OnDisk::Folder
        } else {
            OnDisk::Missing
        }
    }

    /// Each entry as "shown <- place, mark, duplicate".
    fn entry_lines(row: &Row) -> Vec<String> {
        row.entries
            .as_ref()
            .unwrap()
            .iter()
            .map(|entry| {
                format!(
                    "{} <- {} {} {}",
                    entry.shown,
                    entry.added_by.as_ref().map_or("?", |at| &at.words),
                    entry.on_disk.as_ref().map_or("-", |found| &found.words),
                    entry.duplicate.as_ref().map_or("", |twice| &twice.words),
                )
                .trim_end()
                .to_string()
            })
            .collect()
    }

    #[test]
    fn a_list_row_carries_its_entries_with_their_lines_and_marks() {
        let vars = [Var::new(
            RawText::from("PATH"),
            vec![
                layer("/etc/profile", 1, Some("/usr/bin:/opt/none")),
                layer(
                    "/home/u/.profile",
                    9,
                    Some("/home/u/bin:/usr/bin:/opt/none:bin:/usr/bin"),
                ),
            ],
        )];
        let view = view_of(&vars);
        assert_eq!(
            entry_lines(&view.rows[0]),
            [
                "/home/u/bin <- ~/.profile:9 no such folder",
                "/usr/bin <- /etc/profile:1 a folder twice",
                "/opt/none <- /etc/profile:1 no such folder",
                // A relative entry gets no mark: its problem says why.
                "bin <- ~/.profile:9 -",
                "/usr/bin <- ~/.profile:9 a folder twice",
            ]
        );
        let first = &view.rows[0].entries.as_ref().unwrap()[0];
        // The place in the variable's layers, for the link to the stack.
        assert_eq!(first.layer, 1);
        assert_eq!(first.unknown, None);
    }

    #[test]
    fn a_part_from_the_login_is_one_entry_without_a_mark() {
        let mut from_login = layer("/home/u/.profile", 9, Some("/usr/bin:$PATH"));
        from_login.doubts = vec![Doubt::PartlyKnown(vec![
            enviromentat_core::model::Unknown::FromLogin(RawText::from("PATH")),
        ])];
        let vars = [Var::new(RawText::from("PATH"), vec![from_login])];
        let view = view_of(&vars);
        let entries = view.rows[0].entries.as_ref().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].shown, "$PATH");
        assert_eq!(entries[1].on_disk, None);
        assert_eq!(
            entries[1].unknown.as_deref(),
            Some("`$PATH` comes from the login")
        );
    }

    /// Spec §7.4: a masked value never crosses, so neither does the text a doubt names.
    #[test]
    fn a_hidden_values_doubts_dont_show_it() {
        let mut secret = layer("/f", 1, Some("$(echo hunter2)"));
        secret.doubts = vec![Doubt::PartlyKnown(vec![
            enviromentat_core::model::Unknown::Runtime(RawText::from("$(echo hunter2)")),
        ])];
        let vars = [Var::new(RawText::from("API_TOKEN"), vec![secret])];
        let hidden = serde_json::to_string(&view_of(&vars)).unwrap();
        assert!(!hidden.contains("hunter2"), "{hidden}");
        let mut asked = request(None);
        asked.reveal = Reveal::Names(vec![RawText::from("API_TOKEN")]);
        let shown = build(
            &asked,
            WhatWasRead::vars(&vars),
            SystemInfo::default(),
            0,
            Path::new("/home/u"),
            &only_usr_bin,
        );
        assert!(serde_json::to_string(&shown).unwrap().contains("hunter2"));
    }

    #[test]
    fn only_a_shown_list_value_has_entries() {
        let mut secret = Var::new(
            RawText::from("PATH"),
            vec![layer("/f", 1, Some("/fixture-secret"))],
        );
        secret.sensitive = true;
        let not_a_list = var("EDITOR", Some("/usr/bin/vi"));
        let view = view_of(&[secret, not_a_list]);
        assert!(view.rows.iter().all(|row| row.entries.is_none()));
        let json = serde_json::to_string(&view).unwrap();
        assert!(!json.contains("fixture-secret"), "{json}");
    }

    #[test]
    fn a_row_carries_its_stack_in_reading_order() {
        let mut not_read = layer("/home/u/.profile", 4, Some("nano"));
        not_read.skipped = Some(SkipReason::TurnedOff);
        let mut guessed = layer("/home/u/.bashrc", 7, Some("vim"));
        guessed.doubts = vec![Doubt::MayNotRun(Condition::If)];
        let vars = [Var::new(
            RawText::from("EDITOR"),
            vec![layer("/etc/profile", 2, Some("vi")), not_read, guessed],
        )];
        let stack = &view_of(&vars).rows[0].stack;
        let roles: Vec<(&str, &Role)> = stack
            .iter()
            .map(|layer| (layer.role.words.as_str(), &layer.role.fact))
            .collect();
        assert_eq!(
            roles,
            [
                ("replaced by ~/.bashrc:7", &Role::Overridden),
                (
                    "turned off (links to /dev/null)",
                    &Role::NotRead(SkipReason::TurnedOff)
                ),
                ("decides the value", &Role::Decides),
            ]
        );
        assert_eq!(stack[2].at.as_ref().unwrap().words, "~/.bashrc:7");
        assert!(stack[2].setting.doubts_words.is_some());
        // Read from the file, not run: said once per layer (spec §10).
        assert_eq!(
            stack[0].provenance.as_ref().unwrap().words,
            "read from the file, without running it"
        );
    }

    #[test]
    fn every_layer_of_a_secret_is_masked() {
        let vars = [Var::new(
            RawText::from("GH_TOKEN"),
            vec![
                layer("/f", 1, Some("fixture-secret-1")),
                layer("/f", 2, Some("fixture-secret-2")),
            ],
        )];
        let view = view_of(&vars);
        assert!(
            view.rows[0]
                .stack
                .iter()
                .all(|layer| layer.setting.value == Value::Masked)
        );
        // What each line does is said without the value.
        assert_eq!(
            view.rows[0].stack[0].does.words,
            "sets it to a hidden value"
        );
        let json = serde_json::to_string(&view).unwrap();
        assert!(!json.contains("fixture-secret"), "{json}");
    }

    #[test]
    fn each_line_says_what_it_does() {
        let adds = |line, value: &str, before: &str, after: &str| Layer {
            effect: enviromentat_core::model::Effect::Adds {
                before: RawText::from(before),
                after: RawText::from(after),
            },
            ..layer("/home/u/.profile", line, Some(value))
        };
        let does = |name: &str, layers: Vec<Layer>| -> Vec<String> {
            let vars = [Var::new(RawText::from(name), layers)];
            let stack = view_of(&vars).rows[0].stack.clone();
            stack.into_iter().map(|layer| layer.does.words).collect()
        };
        assert_eq!(
            does(
                "PATH",
                vec![
                    layer("/etc/profile", 1, Some("/usr/bin")),
                    adds(2, "/home/u/bin:/usr/bin", "/home/u/bin:", ""),
                    adds(3, "/a:/b:/usr/bin:/c", "/a:/b:", ":/c"),
                    adds(4, "/usr/bin:", "", ":"),
                    adds(5, "/usr/bin", "", ""),
                ]
            ),
            [
                "sets it to `/usr/bin`",
                "adds `~/bin` in front",
                "adds `/a` and `/b` in front and `/c` at the end",
                "adds an empty entry at the end",
                "leaves it as it was",
            ]
        );
        // Not a list: the text as it is, and no `~`, since it isn't a place.
        assert_eq!(
            does(
                "OPTS",
                vec![
                    layer("/f", 1, None),
                    layer("/f", 2, Some("")),
                    adds(3, "-C /home/u", "", "-C /home/u"),
                ]
            ),
            [
                "unsets it",
                "sets it to nothing (empty)",
                "adds `-C /home/u` at the end",
            ]
        );
    }

    #[test]
    fn a_line_that_runs_again_isnt_replaced_by_its_own_place() {
        // Stock Ubuntu: byobu-launch is read five times, from five branches.
        let again = || layer("/usr/bin/byobu-launch", 46, Some("/usr"));
        let vars = [Var::new(
            RawText::from("BYOBU_PREFIX"),
            vec![again(), again()],
        )];
        let stack = &view_of(&vars).rows[0].stack;
        assert_eq!(
            stack[0].role.words,
            "replaced when the same line runs again"
        );
        assert_eq!(stack[1].role.words, "decides the value");
    }
}
