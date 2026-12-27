//! Facts into words: what the front ends (the CLI, the GUI) show for the facts `core`
//! and the collectors return (spec §5: core returns facts, never sentences).
//!
//! One function per kind of fact. The words themselves are in `locales/en/words.ftl`
//! (Fluent), keyed by the facts' kinds; these functions pick the message and fill it in.

pub mod how_to;
mod messages;
pub mod path_folders;
pub mod server;

use std::sync::LazyLock;

pub use fluent::FluentValue;
pub use messages::Messages;

use enviromentat_core::RawText;
use enviromentat_core::lists::{Duplicate, OnDisk};
use enviromentat_core::masking::MASK;
use enviromentat_core::model::{
    Checked, Condition, Consequence, Context, Differs, Doubt, FileNote, Host, LineNote,
    LineProblem, Location, NotChecked, NotShown, NotSupported, Note, OsError, OsErrorKind, Owner,
    Provenance, Reader, Role, Rules, SkipReason, Source, Sourced, Unknown, UserMode, WhyNotChecked,
};
use enviromentat_core::parts::WhenUnset;
use enviromentat_core::problems::{Grade, ProblemKind, Twin};

/// The messages, loaded on first use. `LazyLock` builds the value the first time it's
/// read, once, even with several threads asking at once.
static WORDS: LazyLock<Messages> =
    LazyLock::new(|| Messages::new(include_str!("../locales/en/words.ftl")));

/// A message from `words.ftl`.
fn get(id: &str, args: &[(&str, FluentValue)]) -> String {
    WORDS.get(id, args)
}

/// Raw text as a Fluent value (shown as is, any bytes that aren't UTF-8 replaced).
fn text(raw: &RawText) -> FluentValue<'static> {
    FluentValue::from(raw.to_string_lossy().into_owned())
}

/// The heading for a group of startup files: which program reads them, and how.
pub fn reader(reader: Reader) -> String {
    let id = match reader {
        Reader::LoginShell => "reader-login-shell",
        Reader::Pam => "reader-pam",
        Reader::EnvironmentD => "reader-environment-d",
    };
    get(id, &[])
}

/// What a view of `context` shows, as a heading.
pub fn context(context: &Context) -> String {
    match &context.source {
        Source::Terminal => match &context.host {
            Host::Local => get("context-terminal", &[]),
            Host::Ssh { alias_or_host } => get(
                "context-terminal-ssh",
                &[("host", alias_or_host.clone().into())],
            ),
        },
        Source::Desktop => get("context-desktop", &[]),
        Source::Process(pid) => get("context-process", &[("pid", (*pid).into())]),
        Source::Project(folder) => get("context-project", &[("folder", text(folder))]),
    }
}

/// Where a view is from: "this computer", or an SSH host.
pub fn host(host: &Host) -> String {
    match host {
        Host::Local => get("host-local", &[]),
        Host::Ssh { alias_or_host } => get("host-ssh", &[("host", alias_or_host.clone().into())]),
    }
}

/// Whose view it is: "you", "Administrator", or another account's name.
pub fn user(user: &UserMode) -> String {
    match user {
        UserMode::Current => get("user-current", &[]),
        UserMode::Administrator => get("user-administrator", &[]),
        UserMode::Other(name) => get("user-other", &[("name", name.clone().into())]),
    }
}

/// The count of problems by grade, for the status line, then how many files weren't
/// checked, if any (spec §10): "2 likely mistakes · 1 worth a look", or "No problems
/// found · 3 files not checked". `separator` joins the parts.
pub fn problem_count(likely: usize, worth: usize, not_checked: usize, separator: &str) -> String {
    let mut parts = Vec::new();
    if likely > 0 {
        parts.push(get("problems-likely", &[("count", likely.into())]));
    }
    if worth > 0 {
        parts.push(get("problems-worth", &[("count", worth.into())]));
    }
    if parts.is_empty() {
        parts.push(get("problems-none", &[]));
    }
    if not_checked > 0 {
        parts.push(get("files-not-checked", &[("count", not_checked.into())]));
    }
    parts.join(separator)
}

/// A file the shell reads that the app didn't, and why: "$user_completion: its path is
/// known only when bash runs".
pub fn file_not_checked(file: &NotChecked) -> String {
    let path = ("path", text(&file.path));
    match &file.why {
        WhyNotChecked::PathNotKnown => get("not-checked-path-not-known", &[path]),
        WhyNotChecked::TooDeep => get("not-checked-too-deep", &[path]),
        WhyNotChecked::Loop => get("not-checked-loop", &[path]),
        WhyNotChecked::NotReadable { error } => match error.kind {
            OsErrorKind::PermissionDenied => get("not-checked-permission", &[path]),
            OsErrorKind::Other => get(
                "not-checked-other",
                &[path, ("message", error.message.clone().into())],
            ),
        },
    }
}

/// One way a file is reached: the reading lines, outermost first, as places joined by
/// arrows: "/etc/bash.bashrc:12 → /usr/share/bash-completion/bash_completion:2281".
pub fn reached(way: &[Location]) -> String {
    let places: Vec<String> = way.iter().map(place).collect();
    places.join(" → ")
}

/// Said for a fact the status line couldn't find.
pub fn not_detected() -> String {
    get("not-detected", &[])
}

/// Whose rules the startup files are read with, and how they were checked for this
/// release: "Linux Mint's rules, checked on a real machine".
pub fn rules(rules: &Rules) -> String {
    let platform = || FluentValue::from(rules.platform.clone());
    match rules.checked {
        Checked::RealMachine => get("rules-real-machine", &[("platform", platform())]),
        Checked::Fixtures => get("rules-fixtures", &[("platform", platform())]),
        Checked::NotChecked => get(
            "rules-not-checked",
            &[
                ("platform", platform()),
                ("not-checked", not_checked(rules).unwrap_or_default().into()),
            ],
        ),
    }
}

/// For the status line, only when the rules weren't checked for this release: "not
/// checked for 27".
pub fn not_checked(rules: &Rules) -> Option<String> {
    if rules.checked != Checked::NotChecked {
        return None;
    }
    Some(match &rules.release {
        Some(release) => get(
            "not-checked-release",
            &[("release", release.clone().into())],
        ),
        None => get("not-checked-no-release", &[]),
    })
}

/// Why nothing is shown, in paragraphs: what's missing, what was found, how near a
/// manifest came, and where the procedure for adding one is (spec §12).
pub fn not_supported(refused: &NotSupported) -> Vec<String> {
    let mut paragraphs = vec![get("not-supported", &[])];
    paragraphs.extend(what_was_found(refused));
    paragraphs.push(get("not-supported-how", &[]));
    paragraphs
}

/// The middle of [`not_supported`]: what was found, and what differs from the manifest
/// whose ID matched. On its own for `manifest check`, whose reader is writing that
/// manifest (spec §3).
pub fn what_was_found(refused: &NotSupported) -> Vec<String> {
    let or_not_found = |value: &Option<String>| {
        FluentValue::from(value.clone().unwrap_or_else(|| get("not-found", &[])))
    };
    let found = &refused.found;
    let mut paragraphs = vec![get(
        // Without a name for people, the ID alone, rather than "not found (ID …)".
        if found.distro.is_some() {
            "not-supported-found"
        } else {
            "not-supported-found-unnamed"
        },
        &[
            ("distro", or_not_found(&found.distro)),
            ("id", or_not_found(&found.id)),
            ("init", or_not_found(&found.init)),
            ("shell", or_not_found(&found.shell)),
        ],
    )];
    if let Some(near) = &refused.near {
        let differs: Vec<String> = near
            .differs
            .iter()
            .map(|differs| {
                let (id, expected, found) = match differs {
                    Differs::Init { expected, found } => ("differs-init", expected, found),
                    Differs::Shell { expected, found } => ("differs-shell", expected, found),
                };
                let expected = ("expected", FluentValue::from(expected.clone()));
                match found {
                    Some(found) => get(id, &[expected, ("found", found.clone().into())]),
                    None => get(&format!("{id}-missing"), &[expected]),
                }
            })
            .collect();
        paragraphs.push(get(
            "not-supported-near",
            &[
                ("platform", near.platform.clone().into()),
                ("differs", join_list(&differs).into()),
            ],
        ));
    }
    paragraphs
}

/// A word for a label `id` in the words file with no variables (the change marks).
pub fn label(id: &str) -> String {
    get(id, &[])
}

/// What a view leaves out, as a sentence.
pub fn not_shown(not_shown: NotShown) -> String {
    match not_shown {
        NotShown::InheritedFromDesktopAndLogin => get("not-shown-inherited", &[]),
        NotShown::NothingForSsh => get("not-shown-ssh", &[]),
    }
}

/// How seriously to take a problem, as a short label.
pub fn grade(grade: Grade) -> String {
    match grade {
        Grade::LikelyMistake => get("grade-likely-mistake", &[]),
        Grade::WorthALook => get("grade-worth-a-look", &[]),
    }
}

/// What a problem means for the user, as a sentence (spec §10, the pane's first item).
/// Never holds a value: either side could be a secret.
pub fn problem(kind: &ProblemKind) -> String {
    match kind {
        ProblemKind::TwinOfSystemName { name, meant, how } => {
            let id = match how {
                Twin::Case => "setup-problem-twin-case",
                Twin::Lookalike => "setup-problem-twin-lookalike",
            };
            get(id, &[("name", text(name)), ("meant", text(meant))])
        }
        ProblemKind::ProxyPairDisagrees { lower, upper } => get(
            "setup-problem-proxy-pair",
            &[("lower", text(lower)), ("upper", text(upper))],
        ),
        ProblemKind::NotPortableName { name } => {
            get("setup-problem-not-portable", &[("name", text(name))])
        }
        ProblemKind::OrderByLanguage { name, files } => {
            let files: Vec<String> = files
                .iter()
                .map(|f| f.to_string_lossy().into_owned())
                .collect();
            get(
                "setup-problem-order-by-language",
                &[("name", text(name)), ("files", join_list(&files).into())],
            )
        }
        ProblemKind::DiffersOnlyInCase { names } => {
            let names: Vec<String> = names
                .iter()
                .map(|name| format!("`{}`", name.to_string_lossy()))
                .collect();
            get(
                "setup-problem-differs-only-in-case",
                &[("names", join_list(&names).into())],
            )
        }
        ProblemKind::EmptyListEntry { name } => {
            // Where an empty entry lets in whatever is in the current folder, say so
            // (spec §10).
            let id = match name.as_bytes() {
                b"PATH" => "setup-problem-empty-entry-programs",
                b"LD_LIBRARY_PATH" => "setup-problem-empty-entry-libraries",
                _ => "setup-problem-empty-entry",
            };
            get(id, &[("name", text(name))])
        }
        ProblemKind::RelativeListEntry { name, entry } => get(
            "setup-problem-relative-entry",
            &[("name", text(name)), ("entry", visible(entry).into())],
        ),
        ProblemKind::SpacesInListEntry { name, entry } => get(
            "setup-problem-spaces-in-entry",
            &[("name", text(name)), ("entry", visible(entry).into())],
        ),
        ProblemKind::DuplicateListEntry { name, entry } => get(
            "setup-problem-duplicate-entry",
            &[("name", text(name)), ("entry", visible(entry).into())],
        ),
        ProblemKind::StartupFileNotRead {
            file,
            read_instead,
            names,
        } => {
            let names: Vec<String> = names
                .iter()
                .map(|name| format!("`{}`", name.to_string_lossy()))
                .collect();
            get(
                "setup-problem-startup-file-not-read",
                &[
                    ("file", text(file)),
                    ("read-instead", text(read_instead)),
                    ("names", join_list(&names).into()),
                ],
            )
        }
    }
}

/// A list entry with spaces and tabs at either end made visible (spec §10: `␣/opt/bin`),
/// since a plain space can't be seen.
pub fn visible(entry: &RawText) -> String {
    let text = entry.to_string_lossy();
    let core = text.trim_matches([' ', '\t']);
    let start = text.len() - text.trim_start_matches([' ', '\t']).len();
    let marks = |part: &str| -> String {
        part.chars()
            .map(|c| if c == '\t' { '⇥' } else { '␣' })
            .collect()
    };
    if core.is_empty() {
        return marks(&text);
    }
    let end = start + core.len();
    format!("{}{core}{}", marks(&text[..start]), marks(&text[end..]))
}

/// What a line that adds to a value adds: each piece as text, on either side; empty when
/// that side adds nothing.
pub fn does_add(in_front: &[String], at_the_end: &[String]) -> String {
    let list = |pieces: &[String]| {
        let pieces: Vec<String> = pieces
            .iter()
            .map(|piece| match piece.as_str() {
                "" => get("does-added-empty", &[]),
                piece => get("does-added", &[("text", piece.into())]),
            })
            .collect();
        join_list(&pieces)
    };
    match (in_front.is_empty(), at_the_end.is_empty()) {
        (true, true) => get("does-nothing", &[]),
        (false, true) => get("does-adds-in-front", &[("front", list(in_front).into())]),
        (true, false) => get("does-adds-at-the-end", &[("end", list(at_the_end).into())]),
        (false, false) => get(
            "does-adds-both",
            &[
                ("front", list(in_front).into()),
                ("end", list(at_the_end).into()),
            ],
        ),
    }
}

/// What a line that sets a value outright does.
pub fn does_set(value: &str) -> String {
    if value.is_empty() {
        get("does-sets-empty", &[])
    } else {
        get("does-sets", &[("value", value.into())])
    }
}

/// The part of the layer set at `at` in the result: decides the value, is replaced (at
/// `replaced_by`, when known), is kept, or isn't read (with why).
pub fn role(role: &Role, at: Option<&Location>, replaced_by: Option<&Location>) -> String {
    match role {
        Role::Decides => get("role-decides", &[]),
        Role::Overridden => match replaced_by {
            // A file read more than once: naming the place would point the line at itself.
            Some(by) if Some(by) == at => get("role-overridden-same-line", &[]),
            Some(at) => get("role-overridden", &[("place", place(at).into())]),
            None => get("role-overridden-no-place", &[]),
        },
        Role::AddedTo => get("role-added-to", &[]),
        Role::NotRead(reason) => skip_reason(reason),
    }
}

/// Whose a startup file is, in one word (spec §10, By place).
pub fn owner(owner: Owner) -> String {
    let id = match owner {
        Owner::Yours => "owner-yours",
        Owner::System => "owner-system",
        Owner::App => "owner-app",
    };
    get(id, &[])
}

/// How sure a layer is, by where it was seen (spec §2.3).
pub fn provenance(provenance: Provenance) -> String {
    let id = match provenance {
        Provenance::Observed => "provenance-observed",
        Provenance::Traced => "provenance-traced",
        Provenance::Parsed => "provenance-parsed",
        Provenance::Unknown => "provenance-unknown",
    };
    get(id, &[])
}

/// What is at a list entry's path, as a short phrase beside its ✓ or ✗.
pub fn on_disk(found: &OnDisk) -> String {
    match found {
        OnDisk::Folder => get("on-disk-folder", &[]),
        OnDisk::NotAFolder => get("on-disk-not-a-folder", &[]),
        OnDisk::Missing => get("on-disk-missing", &[]),
        OnDisk::CouldNotLook(error) => match error.kind {
            OsErrorKind::PermissionDenied => get("on-disk-not-looked-permission", &[]),
            OsErrorKind::Other => get(
                "on-disk-not-looked-other",
                &[("message", error.message.clone().into())],
            ),
        },
    }
}

/// What the tree says beside an entry that is in its list more than once (spec §10).
pub fn duplicate(duplicate: &Duplicate) -> String {
    match duplicate {
        Duplicate::Counted => get("duplicate-counted", &[]),
        Duplicate::IfRuns(at) => get(
            "duplicate-if-runs",
            &[("at", location_words(at, &RawText::default()).into())],
        ),
        Duplicate::FromTheSystem => get("duplicate-from-the-system", &[]),
    }
}

/// A part of a value known only when the files run, and why: "`$PATH` comes from the
/// login".
pub fn unknown(unknown: &Unknown) -> String {
    unknown_words(unknown)
}

/// A part of a value that isn't known, as the table shows it in its place (spec §10):
/// "from the login", "XDG_CACHE_HOME, or /home/u/.cache if it isn't set".
pub fn unknown_part(what: &Unknown, when_unset: Option<&WhenUnset>) -> String {
    let name = match what {
        Unknown::FromLogin(_) => return get("part-from-login", &[]),
        Unknown::Runtime(_) => return get("part-runtime", &[]),
        Unknown::Unseen(name) => ("name", text(name)),
    };
    match when_unset {
        None => get("part-unseen", &[name]),
        Some(WhenUnset::Text(default)) => {
            get("part-unseen-default", &[name, ("default", text(default))])
        }
        Some(WhenUnset::SomethingElse) => get("part-unseen-other", &[name]),
        Some(WhenUnset::Nothing) => get("part-if-set", &[name]),
    }
}

/// Beside a value that may not be set at all, what it hangs on: "only if line 36 runs".
/// `None` when the line is sure to set it. `line` is the layer's own. The reason why it may
/// not run is in the stack ([`doubts`]).
pub fn only_if(doubts: &[Doubt], line: Option<u32>) -> Option<String> {
    if doubts.iter().any(may_not_run) {
        return Some(match line {
            Some(line) => get("only-if-line-runs", &[("line", line.into())]),
            None => get("only-if-it-runs", &[]),
        });
    }
    doubts
        .iter()
        .any(|doubt| matches!(doubt, Doubt::MayNotReachEnvironment(_)))
        .then(|| get("only-if-exported", &[]))
}

/// Whether `doubt` is that the line may not run at all.
fn may_not_run(doubt: &Doubt) -> bool {
    matches!(
        doubt,
        Doubt::MayNotRun(_) | Doubt::ReadConditionally { .. } | Doubt::AfterReturn { .. }
    )
}

/// Beside a line, why it may not set anything: "may not run: inside an `if`". The doubts
/// about the value itself are left out ([`doubts`] gives them all). `None` when the line is
/// sure to set it. `file` is the line's own.
pub fn why_only_if(all: &[Doubt], file: &RawText) -> Option<String> {
    let about_setting: Vec<Doubt> = all
        .iter()
        .filter(|doubt| may_not_run(doubt) || matches!(doubt, Doubt::MayNotReachEnvironment(_)))
        .cloned()
        .collect();
    (!about_setting.is_empty()).then(|| doubts(&about_setting, file))
}

/// The paragraphs of "Where settings come from" (spec §10), in order, as IDs for [`label`].
pub const ABOUT: [&str; 5] = [
    "about-purpose",
    "about-files",
    "about-windows",
    "about-code",
    "about-owners",
];

/// A run of files that set nothing, folded into one line: "4 files that set nothing".
pub fn files_that_set_nothing(count: usize) -> String {
    get("files-that-set-nothing", &[("count", count.into())])
}

/// How many lines beside the deciding one set a variable: "and 2 more lines". `None` for
/// none.
pub fn more_lines(count: usize) -> Option<String> {
    (count > 0).then(|| get("more-lines", &[("count", count.into())]))
}

/// `text` with the account's home folder written `~` wherever a path in it starts there
/// (spec §10: places are written with `~`). For words that name places, never for a value:
/// a value shows exactly what programs get.
pub fn with_tilde(text: &str, home: &str) -> String {
    let home = home.trim_end_matches('/');
    if home.is_empty() {
        return text.to_string();
    }
    let in_a_name = |c: char| c.is_alphanumeric() || "_-.".contains(c);
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(home) {
        let (before, found) = rest.split_at(at);
        out.push_str(before);
        let after = &found[home.len()..];
        // `/home/u` in `/mnt/home/u` or `/home/user` is another folder. What comes before
        // may have been copied already, so it's read from `out`.
        let starts = !out
            .chars()
            .next_back()
            .is_some_and(|c| in_a_name(c) || c == '/' || c == '~');
        // A full stop may end a sentence: only one with a name after it goes on.
        let mut next = after.chars();
        let ends = match next.next() {
            Some('.') => !next.next().is_some_and(in_a_name),
            Some(c) => !in_a_name(c),
            None => true,
        };
        out.push_str(if starts && ends { "~" } else { home });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// A file and line, as "~/.profile:9".
pub fn place(location: &Location) -> String {
    match location.line {
        Some(line) => get(
            "place",
            &[("file", text(&location.file)), ("line", line.into())],
        ),
        None => get("place-no-line", &[("file", text(&location.file))]),
    }
}

/// Why a context passes over a file, as a short phrase to show beside it.
pub fn skip_reason(reason: &SkipReason) -> String {
    match reason {
        SkipReason::NotFirstExisting {
            read_instead,
            among,
        } => {
            // `map` turns each name into text; `collect` gathers them into a Vec so
            // `join_list` can see how many there are.
            let among: Vec<String> = among
                .iter()
                .map(|name| name.to_string_lossy().into_owned())
                .collect();
            get(
                "skip-not-first-existing",
                &[
                    ("read-instead", text(read_instead)),
                    ("among", join_list(&among).into()),
                ],
            )
        }
        SkipReason::ReplacedBy { winner } => get("skip-replaced-by", &[("winner", text(winner))]),
        SkipReason::TurnedOff => get("skip-turned-off", &[]),
        SkipReason::NotInteractive { at } => {
            get("skip-not-interactive", &[("at", place(at).into())])
        }
        SkipReason::NoFolder { path, at } => get(
            "skip-no-folder",
            &[("at", place(at).into()), ("path", text(path))],
        ),
        SkipReason::FolderThere { path, at } => get(
            "skip-folder-there",
            &[("at", place(at).into()), ("path", text(path))],
        ),
        SkipReason::InListAlready { entry, name, at } => get(
            "skip-in-list-already",
            &[
                ("at", place(at).into()),
                ("entry", text(entry)),
                ("name", text(name)),
            ],
        ),
    }
}

/// Why a layer may be wrong: each doubt's reason, joined (spec §5). `file` is the layer's
/// own file, so lines in it read "line 12" and lines elsewhere name their file. Files
/// not read (`AfterUnfollowed`) are one reason, in the place of the first: named when
/// there is one, counted when more (each is listed under the line that reads it).
pub fn doubts(doubts: &[Doubt], file: &RawText) -> String {
    let not_read = doubts
        .iter()
        .filter(|d| matches!(d, Doubt::AfterUnfollowed(_)))
        .count();
    let mut reasons: Vec<String> = Vec::new();
    let mut counted = false;
    for d in doubts {
        if not_read > 1 && matches!(d, Doubt::AfterUnfollowed(_)) {
            // Only the first of them gives the reason; the others are in its count.
            if !counted {
                reasons.push(get(
                    "doubt-after-unfollowed-many",
                    &[("count", not_read.into())],
                ));
                counted = true;
            }
            continue;
        }
        reasons.push(doubt(d, file));
    }
    reasons.join(&get("doubt-separator", &[]))
}

/// One doubt's reason.
pub fn doubt(doubt: &Doubt, file: &RawText) -> String {
    match doubt {
        Doubt::MayNotRun(condition) => get(
            "doubt-may-not-run",
            &[("condition", condition_words(*condition).into())],
        ),
        Doubt::PartlyKnown(parts) => {
            let parts: Vec<String> = parts.iter().map(unknown_words).collect();
            get("doubt-partly-known", &[("parts", join_list(&parts).into())])
        }
        Doubt::FromOtherLines(locations) => {
            let lines: Vec<String> = locations.iter().map(|l| location_words(l, file)).collect();
            get(
                "doubt-from-other-lines",
                &[("lines", join_list(&lines).into())],
            )
        }
        Doubt::ReadConditionally { at, condition } => get(
            "doubt-read-conditionally",
            &[
                ("at", place(at).into()),
                ("condition", condition_words(*condition).into()),
            ],
        ),
        Doubt::MayNotReachEnvironment(places) => {
            let words: Vec<String> = places.iter().map(|l| location_words(l, file)).collect();
            get(
                "doubt-may-not-reach",
                &[
                    ("places", join_list(&words).into()),
                    ("count", places.len().into()),
                ],
            )
        }
        Doubt::OrderByLanguage(files) => {
            let files: Vec<String> = files
                .iter()
                .map(|f| f.to_string_lossy().into_owned())
                .collect();
            get(
                "doubt-order-by-language",
                &[("files", join_list(&files).into())],
            )
        }
        Doubt::AfterReturn { at, condition } => get(
            "doubt-after-return",
            &[
                ("at", place(at).into()),
                ("condition", condition_words(*condition).into()),
            ],
        ),
        Doubt::AfterUnfollowed(path) => get("doubt-after-unfollowed", &[("path", text(path))]),
    }
}

fn condition_words(condition: Condition) -> String {
    let id = match condition {
        Condition::If => "condition-if",
        Condition::Case => "condition-case",
        Condition::Loop => "condition-loop",
        Condition::Braces => "condition-braces",
        Condition::AndOr => "condition-and-or",
    };
    get(id, &[])
}

fn unknown_words(unknown: &Unknown) -> String {
    match unknown {
        Unknown::FromLogin(name) => get("unknown-from-login", &[("name", text(name))]),
        Unknown::Unseen(name) => get("unknown-unseen", &[("name", text(name))]),
        Unknown::Runtime(source) => get(
            "unknown-runtime",
            &[("source", runtime_part(source).into())],
        ),
    }
}

/// A part known only at runtime, as shown in values and reasons: as written when short,
/// else shortened. A command substitution becomes `$(…)` or `` `…` `` (the command
/// can run to many lines), anything else is cut at 30 characters.
pub fn runtime_part(source: &RawText) -> String {
    let text = source.to_string_lossy();
    if !text.contains('\n') && text.chars().count() <= 30 {
        text.into_owned()
    } else if text.starts_with("$(") {
        "$(…)".to_string()
    } else if text.starts_with('`') {
        "`…`".to_string()
    } else {
        let start: String = text.chars().take(30).collect();
        format!("{start}…")
    }
}

/// A layer's value for display, with each long runtime part its doubts name shortened
/// (`runtime_part`). The snapshot keeps the value whole; this is only how it's shown.
pub fn shown_value(value: &RawText, doubts: &[Doubt]) -> String {
    let mut text = value.to_string_lossy().into_owned();
    for doubt in doubts {
        let Doubt::PartlyKnown(parts) = doubt else {
            continue;
        };
        for part in parts {
            if let Unknown::Runtime(source) = part {
                text = text.replace(source.to_string_lossy().as_ref(), &runtime_part(source));
            }
        }
    }
    text
}

/// "line 12" in `file` itself, "/etc/profile line 3" elsewhere.
fn location_words(location: &Location, file: &RawText) -> String {
    let line = match location.line {
        Some(line) => get("location-line", &[("line", line.into())]),
        None => get("location-some-line", &[]),
    };
    if &location.file == file {
        line
    } else {
        get(
            "location-in-file",
            &[("file", text(&location.file)), ("line", line.into())],
        )
    }
}

/// A note about a snapshot or a group of files, as a sentence.
pub fn note(note: &Note) -> String {
    match note {
        Note::StartedWith => get("note-started-with", &[]),
        Note::NoSettings => get("note-no-settings", &[]),
        Note::Malformed { count } => get("note-malformed", &[("count", (*count).into())]),
        Note::SetMoreThanOnce { name } => get("note-set-more-than-once", &[("name", text(name))]),
        Note::Masked { count } => get(
            "note-masked",
            &[("count", (*count).into()), ("mask", MASK.into())],
        ),
        Note::RunsPrograms { program } => get("note-runs-programs", &[("program", text(program))]),
        Note::FolderNotReadable { folder, error } => get(
            "note-about",
            &[("path", text(folder)), ("text", not_readable(error).into())],
        ),
        Note::ConfigHomeAssumed { assumed, message } => get(
            "note-config-home-assumed",
            &[
                ("assumed", text(assumed)),
                ("message", message.as_str().into()),
            ],
        ),
        Note::File { file, note } => get(
            "note-about",
            &[("path", text(file)), ("text", file_note(note).into())],
        ),
    }
}

/// A note about one file, as a sentence (without the file's name).
pub fn file_note(note: &FileNote) -> String {
    match note {
        FileNote::Line { line, note } => get(
            "file-note-line",
            &[("line", (*line).into()), ("text", line_note(note).into())],
        ),
        FileNote::NotReadable { error } => not_readable(error),
        FileNote::PamEnvConfSettings => get("file-note-pam-env-conf", &[]),
    }
}

/// A note about one line, as the rest of a sentence after "Line n: ".
fn line_note(note: &LineNote) -> String {
    match note {
        LineNote::Ignored {
            problem,
            consequence,
        } => get(
            "line-ignored",
            &[
                ("problem", line_problem(*problem).into()),
                ("consequence", consequence_of(*consequence).into()),
            ],
        ),
        LineNote::ReadsAnotherFile { path, outcome } => {
            let id = match outcome {
                Sourced::Followed => "line-reads-followed",
                Sourced::NotThere => "line-reads-not-there",
                Sourced::PathNotKnown => "line-reads-path-not-known",
                Sourced::SetsNothing => "line-reads-sets-nothing",
                Sourced::TooDeep => "line-reads-too-deep",
                Sourced::Loop => "line-reads-loop",
            };
            get(id, &[("path", text(path))])
        }
    }
}

fn line_problem(problem: LineProblem) -> String {
    let id = match problem {
        LineProblem::NoEquals => "problem-no-equals",
        LineProblem::ExportNotAllowed => "problem-export-not-allowed",
        LineProblem::InvalidName => "problem-invalid-name",
        LineProblem::UnclosedQuote => "problem-unclosed-quote",
        LineProblem::QuotesNotAroundWholeValue => "problem-quotes-not-around-whole-value",
        LineProblem::UnclosedQuoteOrBracket => "problem-unclosed-quote-or-bracket",
        LineProblem::UnclosedHereDocument => "problem-unclosed-here-document",
        LineProblem::ExportNotRead => "problem-export-not-read",
    };
    get(id, &[])
}

fn consequence_of(consequence: Consequence) -> String {
    let id = match consequence {
        Consequence::IgnoredBySystemd => "consequence-ignored-by-systemd",
        Consequence::IgnoredByPam => "consequence-ignored-by-pam",
        Consequence::LeftOut => "consequence-left-out",
        Consequence::RestOfFileLeftOut => "consequence-rest-of-file-left-out",
        Consequence::MayBeMissing => "consequence-may-be-missing",
    };
    get(id, &[])
}

/// Why a file or folder couldn't be read. Permission is worded here; any other error
/// keeps the system's own message, which is what a user would search for.
fn not_readable(error: &OsError) -> String {
    match error.kind {
        OsErrorKind::PermissionDenied => get("not-readable-permission", &[]),
        OsErrorKind::Other => get(
            "not-readable-other",
            &[("message", error.message.clone().into())],
        ),
    }
}

/// Text with control characters written as escapes, so one value stays on one line and
/// can't send terminal control codes (collected text is untrusted, spec §11). Used by
/// every front end for names, values and paths.
pub fn escape(text: &str) -> String {
    // `fmt::Write` lets `write!` add to a `String`.
    use std::fmt::Write;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            // Writing to a `String` can't fail, so the `Result` is safe to ignore.
            c if c.is_control() => {
                let _ = write!(out, "\\u{{{:x}}}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out
}

/// "a", "a and b", "a, b and c".
fn join_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        // A slice pattern: everything but the last, then the last.
        [rest @ .., last] => get(
            "list-last",
            &[
                ("rest", rest.join(&get("list-separator", &[])).into()),
                ("last", last.clone().into()),
            ],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enviromentat_core::RawText;

    #[test]
    fn the_bash_profile_trap_reads_as_before() {
        let reason = SkipReason::NotFirstExisting {
            read_instead: RawText::from("~/.bash_profile"),
            among: vec![
                RawText::from("~/.bash_profile"),
                RawText::from("~/.bash_login"),
                RawText::from("~/.profile"),
            ],
        };
        assert_eq!(
            skip_reason(&reason),
            "not read here: ~/.bash_profile exists, and bash reads only the first of \
             ~/.bash_profile, ~/.bash_login and ~/.profile"
        );
    }

    #[test]
    fn a_folder_in_the_list_already_reads_plainly() {
        let reason = SkipReason::InListAlready {
            entry: RawText::from("/snap/bin"),
            name: RawText::from("PATH"),
            at: Location {
                file: RawText::from("/etc/profile.d/apps-bin-path.sh"),
                line: Some(4),
            },
        };
        assert_eq!(
            skip_reason(&reason),
            "not run: /snap/bin is in PATH already, which the `if` at \
             /etc/profile.d/apps-bin-path.sh:4 checks"
        );
    }

    #[test]
    fn environment_d_reasons_read_as_before() {
        let replaced = SkipReason::ReplacedBy {
            winner: RawText::from("/etc/environment.d/10-vendor.conf"),
        };
        assert_eq!(
            skip_reason(&replaced),
            "not read: replaced by /etc/environment.d/10-vendor.conf"
        );
        assert_eq!(
            skip_reason(&SkipReason::TurnedOff),
            "turned off (links to /dev/null)"
        );
    }

    fn line(line: u32, problem: LineProblem, consequence: Consequence) -> FileNote {
        FileNote::Line {
            line,
            note: LineNote::Ignored {
                problem,
                consequence,
            },
        }
    }

    /// Every sentence exactly as the parsers and collectors wrote it before notes became
    /// facts (2026-12-12), so the CLI's output doesn't change.
    #[test]
    fn notes_read_as_before() {
        use Consequence::*;
        use LineProblem::*;
        let cases: Vec<(FileNote, &str)> = vec![
            (
                line(3, NoEquals, IgnoredBySystemd),
                "Line 3: no `=`, so systemd ignores this line.",
            ),
            (
                line(3, ExportNotAllowed, IgnoredBySystemd),
                "Line 3: `export` isn't allowed here, so systemd ignores this line.",
            ),
            (
                line(3, InvalidName, IgnoredBySystemd),
                "Line 3: not a valid name, so systemd ignores this line.",
            ),
            (
                line(3, UnclosedQuote, LeftOut),
                "Line 3: a quote is never closed, so this line is left out.",
            ),
            (
                line(3, NoEquals, LeftOut),
                "Line 3: no `=`, so this line is left out.",
            ),
            (
                line(3, InvalidName, LeftOut),
                "Line 3: not a valid name, so this line is left out.",
            ),
            (
                line(3, QuotesNotAroundWholeValue, IgnoredByPam),
                "Line 3: quotes must go around the whole value, so PAM ignores this line.",
            ),
            (
                line(3, UnclosedQuoteOrBracket, RestOfFileLeftOut),
                "Line 3: a quote or bracket is never closed, so the rest of the file is left out.",
            ),
            (
                line(3, UnclosedHereDocument, RestOfFileLeftOut),
                "Line 3: the text started by `<<` never ends, so the rest of the file is left out.",
            ),
            (
                line(3, ExportNotRead, MayBeMissing),
                "Line 3: it exports settings in a way this app can't read, so what it sets isn't shown.",
            ),
            (
                FileNote::Line {
                    line: 9,
                    note: LineNote::ReadsAnotherFile {
                        path: RawText::from("$NVM_DIR/nvm.sh"),
                        outcome: Sourced::PathNotKnown,
                    },
                },
                "Line 9: reads another file ($NVM_DIR/nvm.sh); which one is known only when it runs, so what it sets isn't shown.",
            ),
            (
                FileNote::Line {
                    line: 15,
                    note: LineNote::ReadsAnotherFile {
                        path: RawText::from("/home/u/.bashrc"),
                        outcome: Sourced::Followed,
                    },
                },
                "Line 15: reads /home/u/.bashrc; what it sets is shown with it.",
            ),
            (
                FileNote::Line {
                    line: 113,
                    note: LineNote::ReadsAnotherFile {
                        path: RawText::from("/usr/share/bash-completion/bash_completion"),
                        outcome: Sourced::SetsNothing,
                    },
                },
                "Line 113: reads /usr/share/bash-completion/bash_completion, which sets no variables, so it isn't followed.",
            ),
            (
                FileNote::PamEnvConfSettings,
                "sets settings in a format this app can't read yet (pam_env.conf).",
            ),
            (
                FileNote::NotReadable {
                    error: OsError {
                        kind: OsErrorKind::PermissionDenied,
                        message: "Permission denied (os error 13)".into(),
                    },
                },
                "not readable as this user.",
            ),
            (
                FileNote::NotReadable {
                    error: OsError {
                        kind: OsErrorKind::Other,
                        message: "Is a directory (os error 21)".into(),
                    },
                },
                "couldn't be read: Is a directory (os error 21).",
            ),
        ];
        for (fact, sentence) in cases {
            assert_eq!(file_note(&fact), sentence);
        }
    }

    #[test]
    fn snapshot_notes_read_as_before() {
        let cases: Vec<(Note, String)> = vec![
            (
                Note::StartedWith,
                "Shows the settings this program started with; changes it made to itself \
                 later don't show."
                    .into(),
            ),
            (
                Note::NoSettings,
                "This process has no settings at all. Kernel threads and processes that are \
                 exiting have none."
                    .into(),
            ),
            (
                Note::Malformed { count: 1 },
                "1 entry was not in NAME=value form and is left out.".into(),
            ),
            (
                Note::Malformed { count: 2 },
                "2 entries were not in NAME=value form and are left out.".into(),
            ),
            (
                Note::SetMoreThanOnce {
                    name: RawText::from("A"),
                },
                "A is set more than once; showing the first, which is what most programs see."
                    .into(),
            ),
            (
                Note::Masked { count: 1 },
                format!("The values of 1 setting that may be secret are masked ({MASK})."),
            ),
            (
                Note::Masked { count: 2 },
                format!("The values of 2 settings that may be secret are masked ({MASK})."),
            ),
            (
                Note::RunsPrograms {
                    program: RawText::from(
                        "/usr/lib/systemd/user-environment-generators/60-flatpak",
                    ),
                },
                "/usr/lib/systemd/user-environment-generators/60-flatpak adds settings by \
                 running a program; anything it adds shows as source unknown."
                    .into(),
            ),
            (
                Note::FolderNotReadable {
                    folder: RawText::from("/etc/environment.d"),
                    error: OsError {
                        kind: OsErrorKind::PermissionDenied,
                        message: "Permission denied (os error 13)".into(),
                    },
                },
                "/etc/environment.d: not readable as this user.".into(),
            ),
            (
                Note::File {
                    file: RawText::from("~/.profile"),
                    note: FileNote::PamEnvConfSettings,
                },
                "~/.profile: sets settings in a format this app can't read yet (pam_env.conf)."
                    .into(),
            ),
        ];
        for (fact, sentence) in cases {
            assert_eq!(note(&fact), sentence);
        }
    }

    #[test]
    fn doubts_say_why() {
        let file = RawText::from("~/.profile");
        let all = [
            Doubt::MayNotRun(Condition::If),
            Doubt::PartlyKnown(vec![
                Unknown::FromLogin(RawText::from("PATH")),
                Unknown::Unseen(RawText::from("XDG_CACHE_HOME")),
                Unknown::Runtime(RawText::from("$(\n  flatpak --installations\n)")),
            ]),
            Doubt::FromOtherLines(vec![
                Location {
                    file: RawText::from("~/.profile"),
                    line: Some(12),
                },
                Location {
                    file: RawText::from("/etc/profile"),
                    line: Some(3),
                },
            ]),
        ];
        assert_eq!(
            doubts(&all, &file),
            "may not run: inside an `if`; partly known: `$PATH` comes from the login, \
             `$XDG_CACHE_HOME` isn't set by any file read here and `$(…)` is known only \
             when it runs; worked out from line 12 and /etc/profile line 3"
        );
    }

    #[test]
    fn the_language_order_says_which_files() {
        let files = vec![
            RawText::from("/etc/profile.d/B.sh"),
            RawText::from("/etc/profile.d/a-b.sh"),
        ];
        assert_eq!(
            super::doubt(&Doubt::OrderByLanguage(files.clone()), &files[0]),
            "which value wins depends on the language setting: /etc/profile.d/B.sh and \
             /etc/profile.d/a-b.sh may be read in either order"
        );
        let kind = ProblemKind::OrderByLanguage {
            name: RawText::from("EDITOR"),
            files,
        };
        assert!(problem(&kind).starts_with(
            "/etc/profile.d/B.sh and /etc/profile.d/a-b.sh set `EDITOR` to different values"
        ));
    }

    #[test]
    fn a_return_names_its_place() {
        let doubt = Doubt::AfterReturn {
            at: Location {
                file: RawText::from("/etc/profile.d/im-config_wayland.sh"),
                line: Some(11),
            },
            condition: Condition::If,
        };
        assert_eq!(
            super::doubt(
                &doubt,
                &RawText::from("/usr/share/im-config/xinputrc.common")
            ),
            "may not run: after a `return` at /etc/profile.d/im-config_wayland.sh:11, inside an `if`"
        );
    }

    #[test]
    fn files_not_read_are_named_when_one_and_counted_when_more() {
        let file = RawText::from("~/.profile");
        let not_read = |path: &str| Doubt::AfterUnfollowed(RawText::from(path));
        let one = [Doubt::MayNotRun(Condition::If), not_read("$NVM_DIR/nvm.sh")];
        assert_eq!(
            doubts(&one, &file),
            "may not run: inside an `if`; may be changed by $NVM_DIR/nvm.sh (not read)"
        );
        // One reason for all of them, in the place of the first: listing nine files on
        // every line made the output unreadable (the real-machine check, 2026-12-12).
        let three = [
            not_read("gettext.sh"),
            Doubt::MayNotRun(Condition::If),
            not_read("$IM_CONFIG_DEFAULT"),
            not_read("$NVM_DIR/nvm.sh"),
        ];
        assert_eq!(
            doubts(&three, &file),
            "may be changed by 3 files not read; may not run: inside an `if`"
        );
        // Each keeps its own words, for the JSON and a later stack view.
        assert_eq!(
            doubt(&three[2], &file),
            "may be changed by $IM_CONFIG_DEFAULT (not read)"
        );
    }

    #[test]
    fn every_condition_has_words() {
        let words: Vec<_> = [
            Condition::If,
            Condition::Case,
            Condition::Loop,
            Condition::Braces,
            Condition::AndOr,
        ]
        .into_iter()
        .map(condition_words)
        .collect();
        assert_eq!(
            words,
            [
                "inside an `if`",
                "inside a `case`",
                "inside a loop",
                "inside `{ }`, usually a function",
                "after `&&` or `||`",
            ]
        );
    }

    #[test]
    fn long_runtime_parts_are_shortened() {
        let cases = [
            ("$(id -u)", "$(id -u)"),
            ("`id -u`", "`id -u`"),
            ("$(\n  id -u\n)", "$(…)"),
            ("`a\nb`", "`…`"),
            (
                "${#SOME_VERY_LONG_VARIABLE_NAME_HERE}",
                "${#SOME_VERY_LONG_VARIABLE_NAM…",
            ),
        ];
        for (source, shown) in cases {
            assert_eq!(runtime_part(&RawText::from(source)), shown);
        }
    }

    #[test]
    fn values_show_long_runtime_parts_shortened() {
        let source = RawText::from("$(\n  flatpak --installations\n)");
        let value = RawText::from("$(\n  flatpak --installations\n):/usr/share");
        let doubts = [Doubt::PartlyKnown(vec![Unknown::Runtime(source)])];
        assert_eq!(shown_value(&value, &doubts), "$(…):/usr/share");
        // No doubts: as it is.
        assert_eq!(shown_value(&value, &[]), value.to_string_lossy());
    }

    #[test]
    fn unknown_parts_say_what_they_are() {
        let raw = RawText::from;
        let unseen = Unknown::Unseen(raw("X"));
        let text = WhenUnset::Text(raw("/a:/b"));
        assert_eq!(
            unknown_part(&Unknown::FromLogin(raw("PATH")), None),
            "from the login"
        );
        assert_eq!(
            unknown_part(&Unknown::Runtime(raw("$(id)")), None),
            "worked out when it runs"
        );
        assert_eq!(unknown_part(&unseen, None), "X, not set in these files");
        assert_eq!(
            unknown_part(&unseen, Some(&text)),
            "X, or /a:/b if it isn't set"
        );
        assert_eq!(
            unknown_part(&unseen, Some(&WhenUnset::SomethingElse)),
            "X, or something else if it isn't set"
        );
        assert_eq!(
            unknown_part(&unseen, Some(&WhenUnset::Nothing)),
            "more, if X is set"
        );
    }

    #[test]
    fn a_line_that_may_not_run_says_only_if() {
        let may_not_run = [Doubt::MayNotRun(Condition::If)];
        assert_eq!(
            only_if(&may_not_run, Some(36)).as_deref(),
            Some("only if line 36 runs")
        );
        assert_eq!(
            only_if(&may_not_run, None).as_deref(),
            Some("only if its line runs")
        );
        assert_eq!(
            only_if(&[Doubt::MayNotReachEnvironment(vec![])], Some(1)).as_deref(),
            Some("only if it was already exported")
        );
        // Said in the stack only (spec §10).
        assert_eq!(
            only_if(&[Doubt::AfterUnfollowed(RawText::from("x"))], Some(1)),
            None
        );
        assert_eq!(more_lines(0), None);
        assert_eq!(more_lines(1).as_deref(), Some("and 1 more line"));
        assert_eq!(more_lines(4).as_deref(), Some("and 4 more lines"));
    }

    #[test]
    fn the_home_folder_is_a_tilde_only_where_a_path_starts_there() {
        let tilde = |text| with_tilde(text, "/home/u");
        assert_eq!(
            tilde("/home/u/.profile:15 → /home/u/.bashrc:113"),
            "~/.profile:15 → ~/.bashrc:113"
        );
        assert_eq!(tilde("`/home/u/bin`, and /home/u."), "`~/bin`, and ~.");
        assert_eq!(tilde("/home/user/x"), "/home/user/x");
        assert_eq!(tilde("/home/u.old/x"), "/home/u.old/x");
        assert_eq!(tilde("/mnt/home/u/x"), "/mnt/home/u/x");
        assert_eq!(tilde("/home/u/home/u/x"), "~/home/u/x");
        assert_eq!(with_tilde("/etc/profile", "/"), "/etc/profile");
    }

    #[test]
    fn control_characters_show_as_escapes() {
        assert_eq!(escape("a\nb\tc\u{1b}[31m"), "a\\nb\\tc\\u{1b}[31m");
    }

    #[test]
    fn readers_and_what_is_not_shown() {
        assert_eq!(
            reader(Reader::LoginShell),
            "Login shell (bash -l), in the order it reads them"
        );
        assert_eq!(
            reader(Reader::Pam),
            "Login (PAM), every file it may read; which ones it does depends on the login"
        );
        assert_eq!(
            reader(Reader::EnvironmentD),
            "systemd user session (environment.d), in the order it reads them"
        );
        assert!(not_shown(NotShown::InheritedFromDesktopAndLogin).starts_with("Read as a login"));
    }

    #[test]
    fn list_problems_say_where_an_empty_entry_lets_things_in() {
        let raw = RawText::from;
        let empty = |name| problem(&ProblemKind::EmptyListEntry { name: raw(name) });
        assert!(empty("PATH").contains("a program in whatever folder"));
        assert!(empty("LD_LIBRARY_PATH").contains("load libraries"));
        assert!(empty("XDG_DATA_DIRS").contains("does nothing there"));
        assert_eq!(
            problem(&ProblemKind::SpacesInListEntry {
                name: raw("PATH"),
                entry: raw(" /opt/bin\t")
            }),
            "`PATH` has `␣/opt/bin⇥`, with a space or tab at one end (shown as ␣ or ⇥): \
             that's a different folder from the one without it."
        );
        assert!(
            problem(&ProblemKind::DuplicateListEntry {
                name: raw("PATH"),
                entry: raw("/usr/bin")
            })
            .starts_with("`/usr/bin` is in `PATH` twice.")
        );
    }

    #[test]
    fn a_file_not_read_says_which_is_read_instead_and_how_to_read_both() {
        let raw = RawText::from;
        assert_eq!(
            problem(&ProblemKind::StartupFileNotRead {
                file: raw("~/.profile"),
                read_instead: raw("~/.bash_profile"),
                names: vec![raw("PATH"), raw("EDITOR")],
            }),
            "`~/.profile` sets `PATH` and `EDITOR`, but bash doesn't read it here: it reads only \
             the first of its startup files that exists, and that's `~/.bash_profile`. A line \
             `. ~/.profile` in `~/.bash_profile` reads it too."
        );
    }

    #[test]
    fn spaces_at_either_end_are_made_visible() {
        assert_eq!(visible(&RawText::from("  a b\t")), "␣␣a b⇥");
        assert_eq!(visible(&RawText::from("/opt")), "/opt");
        assert_eq!(visible(&RawText::from(" ")), "␣");
    }

    #[test]
    fn problems_say_what_they_mean() {
        let raw = RawText::from;
        assert_eq!(
            problem(&ProblemKind::TwinOfSystemName {
                name: raw("Path"),
                meant: raw("PATH"),
                how: Twin::Case
            }),
            "`Path` differs from `PATH` only in upper and lower case, so it's a different \
             setting: programs that read `PATH` don't see it."
        );
        assert!(
            problem(&ProblemKind::TwinOfSystemName {
                name: raw("P\u{0410}TH"),
                meant: raw("PATH"),
                how: Twin::Lookalike
            })
            .contains("another alphabet")
        );
        assert_eq!(
            problem(&ProblemKind::DiffersOnlyInCase {
                names: vec![raw("MY_TOOL"), raw("my_tool")]
            }),
            "`MY_TOOL` and `my_tool` differ only in upper and lower case: they are separate \
             settings, though they look like one."
        );
        assert!(
            problem(&ProblemKind::ProxyPairDisagrees {
                lower: raw("http_proxy"),
                upper: raw("HTTP_PROXY")
            })
            .starts_with("`http_proxy` and `HTTP_PROXY` are set to different values.")
        );
        assert!(problem(&ProblemKind::NotPortableName { name: raw("A-B") }).starts_with("`A-B` "));
        assert_eq!(grade(Grade::LikelyMistake), "Likely a mistake");
        assert_eq!(grade(Grade::WorthALook), "Worth a look");
        let at = Location {
            file: raw("~/.profile"),
            line: Some(9),
        };
        assert_eq!(place(&at), "~/.profile:9");
    }

    #[test]
    fn contexts_and_the_status_line() {
        let terminal = Context {
            host: Host::Local,
            user: UserMode::Current,
            source: Source::Terminal,
        };
        assert_eq!(
            context(&terminal),
            "Your settings, and where each comes from"
        );
        assert_eq!(host(&Host::Local), "this computer");
        assert_eq!(user(&UserMode::Current), "you");
        assert_eq!(problem_count(0, 0, 0, " · "), "No problems found");
        assert_eq!(problem_count(1, 0, 0, " · "), "1 likely mistake");
        assert_eq!(
            problem_count(2, 3, 0, " · "),
            "2 likely mistakes · 3 worth a look"
        );
        assert_eq!(
            problem_count(0, 0, 1, " · "),
            "No problems found · 1 file not checked"
        );
        assert_eq!(
            problem_count(1, 0, 3, " · "),
            "1 likely mistake · 3 files not checked"
        );
        assert_eq!(label("change-new"), "new since the last capture");
    }

    #[test]
    fn rules_say_how_they_were_checked() {
        let mint = |checked, release: Option<&str>| Rules {
            platform: "Linux Mint".to_string(),
            release: release.map(str::to_string),
            checked,
        };
        assert_eq!(
            rules(&mint(Checked::RealMachine, Some("22.3"))),
            "Linux Mint's rules, checked on a real machine"
        );
        assert_eq!(not_checked(&mint(Checked::RealMachine, Some("22.3"))), None);
        assert_eq!(
            rules(&mint(Checked::NotChecked, Some("27"))),
            "Linux Mint's rules, not checked for 27"
        );
        assert_eq!(
            not_checked(&mint(Checked::NotChecked, None)).as_deref(),
            Some("not checked for this release, which wasn't found")
        );
    }

    #[test]
    fn not_supported_says_what_was_found_and_what_differed() {
        use enviromentat_core::model::{Found, Near};
        let refused = NotSupported {
            found: Box::new(Found {
                distro: Some("Ubuntu 24.04.5 LTS".to_string()),
                id: Some("ubuntu".to_string()),
                release: Some("24.04".to_string()),
                init: Some("systemd".to_string()),
                shell: None,
            }),
            near: Some(Near {
                platform: "Ubuntu".to_string(),
                differs: vec![Differs::Shell {
                    expected: "/bin/bash".to_string(),
                    found: None,
                }],
            }),
        };
        let words = not_supported(&refused);
        assert_eq!(words.len(), 4);
        assert_eq!(
            words[1],
            "Found: Ubuntu 24.04.5 LTS (ID ubuntu), init system systemd, login shell not found."
        );
        let unnamed = NotSupported {
            found: Box::new(Found {
                distro: None,
                ..(*refused.found).clone()
            }),
            ..refused.clone()
        };
        assert_eq!(
            not_supported(&unnamed)[1],
            "Found: ID ubuntu, init system systemd, login shell not found."
        );
        assert_eq!(
            words[2],
            "There is one for Ubuntu, but this account's login shell isn't in /etc/passwd \
             (/bin/bash is needed)."
        );
    }

    #[test]
    fn lists_join_with_and() {
        let words =
            |items: &[&str]| -> Vec<String> { items.iter().map(|s| s.to_string()).collect() };
        assert_eq!(join_list(&words(&[])), "");
        assert_eq!(join_list(&words(&["a"])), "a");
        assert_eq!(join_list(&words(&["a", "b"])), "a and b");
        assert_eq!(join_list(&words(&["a", "b", "c"])), "a, b and c");
    }

    #[test]
    fn a_list_entry_says_what_is_there_and_when_it_is_twice() {
        assert_eq!(on_disk(&OnDisk::Folder), "a folder");
        assert_eq!(on_disk(&OnDisk::Missing), "no such folder");
        let locked = OnDisk::CouldNotLook(OsError {
            kind: OsErrorKind::PermissionDenied,
            message: "Permission denied (os error 13)".to_string(),
        });
        assert_eq!(
            on_disk(&locked),
            "couldn't look: a folder on the way isn't readable as this user"
        );
        let at = Location {
            file: RawText::from("/etc/profile.d/Z97-byobu.sh"),
            line: Some(37),
        };
        assert_eq!(
            duplicate(&Duplicate::IfRuns(at)),
            "twice if /etc/profile.d/Z97-byobu.sh line 37 runs"
        );
        assert_eq!(
            duplicate(&Duplicate::FromTheSystem),
            "twice, from the system's own files: harmless"
        );
    }
}
