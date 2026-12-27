//! The data model (spec §5): a snapshot of one context's variables, each with the
//! layers that set it.
//!
//! Everything here is plain data the UI reads; collectors build it. All of it is
//! serialisable (spec §16) so the CLI can export it as JSON.

use std::borrow::Cow;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::RawText;
use crate::masking::{self, MASK};

/// A process id, as `std::process::id()` and `/proc` give it.
pub type Pid = u32;

/// Everything captured from one context at one moment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub captured_at: SystemTime,
    pub context: Context,
    pub system: SystemInfo,
    /// One entry per name; order is the collector's (the UI sorts as it likes).
    pub vars: Vec<Var>,
    pub notes: Vec<Note>,
}

impl Snapshot {
    /// The variable with this name, if the snapshot has it.
    pub fn var(&self, name: &RawText) -> Option<&Var> {
        self.vars.iter().find(|var| &var.name == name)
    }
}

/// Who is looking, where, at what (spec §3: a triple, so more of each can be added
/// later without changing the shape).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
    pub host: Host,
    pub user: UserMode,
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Host {
    Local,
    /// As named in the user's `ssh` command or `~/.ssh/config`.
    Ssh {
        alias_or_host: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UserMode {
    Current,
    Administrator,
    /// Another local account, by login name.
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// A new login shell ("settings terminals see").
    Terminal,
    /// The desktop session ("settings desktop apps see").
    Desktop,
    /// A running process, as it was started.
    Process(Pid),
    /// A project folder's `.env` / `.envrc`, read without running anything.
    Project(RawText),
}

/// What the status line shows (spec §10). `None` means not detected.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemInfo {
    pub distro: Option<String>,
    pub init: Option<String>,
    pub shell: Option<String>,
    pub session_type: Option<String>,
    pub display_manager: Option<String>,
    /// Whose rules the startup files were read with; `None` where no manifest was used.
    pub rules: Option<Rules>,
}

/// The platform manifest whose rules are read, and how they were checked for the release
/// found (spec §3, §12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    /// The manifest's name for people: "Linux Mint".
    pub platform: String,
    /// `VERSION_ID` in `/etc/os-release`, if found.
    pub release: Option<String>,
    pub checked: Checked,
}

/// How a manifest's rules were checked for a release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Checked {
    /// On a machine running that release.
    RealMachine,
    /// Against fixtures from that release only.
    Fixtures,
    /// Not for this release (or none was found): read with the same rules all the same.
    NotChecked,
}

/// What detection reads (spec §12). `None` means not found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    /// `PRETTY_NAME` in `/etc/os-release`, for people.
    pub distro: Option<String>,
    /// `ID` in `/etc/os-release`.
    pub id: Option<String>,
    /// `VERSION_ID` in `/etc/os-release`.
    pub release: Option<String>,
    /// The name of process 1.
    pub init: Option<String>,
    /// The account's login shell in `/etc/passwd`.
    pub shell: Option<String>,
}

/// No manifest matched what was found, so nothing is read: the app doesn't guess (spec §12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotSupported {
    /// Boxed: five texts, kept off the stack so a `Result` carrying this stays small.
    pub found: Box<Found>,
    /// The manifest whose `ID` matched, if one did, and what else differed.
    pub near: Option<Near>,
}

/// A manifest for this distro that didn't match on the rest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Near {
    /// The manifest's name for people: "Ubuntu".
    pub platform: String,
    pub differs: Vec<Differs>,
}

/// One fact that differs from what a manifest asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Differs {
    Init {
        expected: String,
        found: Option<String>,
    },
    Shell {
        expected: String,
        found: Option<String>,
    },
}

/// Something worth saying about a snapshot or a group of files. A fact, with its data,
/// not a sentence: the front ends word it (spec §5). Never holds a value: it could be a
/// secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Note {
    /// A process's settings are those it started with; later changes don't show.
    StartedWith,
    /// The process has no settings at all (a kernel thread, or exiting).
    NoSettings,
    /// Entries of a process's environment not in `NAME=value` form, left out.
    Malformed { count: usize },
    /// A name set more than once in one environment; the first is shown.
    SetMoreThanOnce { name: RawText },
    /// Values of variables that may be secret are masked (spec §11).
    Masked { count: usize },
    /// A program that adds settings by running (a systemd environment generator), so
    /// what it adds is "source unknown".
    RunsPrograms { program: RawText },
    /// A folder that couldn't be listed.
    FolderNotReadable { folder: RawText, error: OsError },
    /// systemd's user manager couldn't be asked for its `XDG_CONFIG_HOME`, so its
    /// default, `assumed`, is used for the user's `environment.d` folder (spec §7.1).
    ConfigHomeAssumed { assumed: RawText, message: String },
    /// Something about one file.
    File { file: RawText, note: FileNote },
}

/// Something worth saying about one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileNote {
    /// About one line of it.
    Line { line: u32, note: LineNote },
    /// The file exists but couldn't be read.
    NotReadable { error: OsError },
    /// The file sets settings in `pam_env.conf`'s format, which isn't parsed yet
    /// (spec §7.2).
    PamEnvConfSettings,
}

/// Something worth saying about one line of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineNote {
    /// The line has a problem, so it has this consequence.
    Ignored {
        problem: LineProblem,
        consequence: Consequence,
    },
    /// The line reads another file (`. file`), with what became of it (spec §7.2). `path`
    /// is the file's path when known (`/home/u/.bashrc`), else as written.
    ReadsAnotherFile { path: RawText, outcome: Sourced },
}

/// A file the shell reads that the app didn't, so problems in it aren't found (spec §10,
/// What wasn't checked).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotChecked {
    /// Its path when known, else as written (`$user_completion`).
    pub path: RawText,
    pub why: WhyNotChecked,
    /// Each way it is reached, once: the `. file` lines that led to it, outermost first,
    /// the reading line last. Empty for a file the shell reads directly.
    pub reached: Vec<Vec<Location>>,
}

/// Why a file the shell reads wasn't.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhyNotChecked {
    /// Its path is known only when the shell runs.
    PathNotKnown,
    /// More than three files below the startup file.
    TooDeep,
    /// Already being read further up the chain.
    Loop,
    /// It couldn't be read.
    NotReadable { error: OsError },
}

/// What became of a `. file` line (spec §7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sourced {
    /// Read: its layers follow, each with this line in `via`.
    Followed,
    /// The file doesn't exist, so it sets nothing.
    NotThere,
    /// The path is built from a variable other than `$HOME`, or from `$(…)`: only
    /// running the shell would say which file it is.
    PathNotKnown,
    /// The platform's list of files known to set no variables names it.
    SetsNothing,
    /// More than three files below the startup file.
    TooDeep,
    /// Already being read further up the chain: it would read itself.
    Loop,
}

/// What is wrong with a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineProblem {
    NoEquals,
    ExportNotAllowed,
    InvalidName,
    UnclosedQuote,
    QuotesNotAroundWholeValue,
    UnclosedQuoteOrBracket,
    /// `<<EOF` with no `EOF` line after it.
    UnclosedHereDocument,
    /// An `export` or `declare -x` whose names or values can't be read here
    /// (`export $(cat .env)`).
    ExportNotRead,
}

/// What follows from a problem with a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Consequence {
    /// systemd ignores the line (environment.d).
    IgnoredBySystemd,
    /// PAM ignores the line.
    IgnoredByPam,
    /// This app leaves the line out.
    LeftOut,
    /// This app leaves the rest of the file out.
    RestOfFileLeftOut,
    /// What the line sets isn't shown.
    MayBeMissing,
}

/// An error from the system, kept as found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsError {
    /// The fact the UI words.
    pub kind: OsErrorKind,
    /// The system's own text, shown as is where the exact error helps (to copy).
    pub message: String,
}

/// The kinds of system error the app words itself; the rest show their own message.
/// (Not `std::io::ErrorKind`, which can't be saved in a snapshot.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OsErrorKind {
    PermissionDenied,
    Other,
}

impl From<&std::io::Error> for OsError {
    fn from(error: &std::io::Error) -> Self {
        let kind = match error.kind() {
            std::io::ErrorKind::PermissionDenied => OsErrorKind::PermissionDenied,
            _ => OsErrorKind::Other,
        };
        OsError {
            kind,
            message: error.to_string(),
        }
    }
}

/// One variable and the layers behind its value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Var {
    pub name: RawText,
    /// Ordered, earliest first; the last one wins. Only layers that apply in this
    /// snapshot's context (spec §5).
    pub layers: Vec<Layer>,
    /// May hold a secret, so masked until revealed. Set from the name and the values by
    /// [`Var::new`], and by the stacks when a hidden value is used in this one; a field
    /// rather than worked out each time because the user will be able to override it later.
    pub sensitive: bool,
}

impl Var {
    /// A variable with these layers, marked sensitive or not from its name.
    pub fn new(name: RawText, layers: Vec<Layer>) -> Self {
        let sensitive = masking::is_sensitive(&name, &layers);
        Var {
            name,
            layers,
            sensitive,
        }
    }

    /// The layer that decides the value: the last one this context reads (not
    /// skipped). `None` if no layer applies.
    pub fn winner(&self) -> Option<&Layer> {
        self.winner_index().map(|index| &self.layers[index])
    }

    /// Every layer this context reads, other than the winner: each one either overridden
    /// or kept by the lines after it ([`Var::role`] says which). Skipped layers are neither
    /// winner nor shadowed.
    pub fn shadowed(&self) -> Vec<&Layer> {
        let winner = self.winner_index();
        self.layers
            .iter()
            .enumerate()
            .filter(|&(index, layer)| layer.skipped.is_none() && Some(index) != winner)
            .map(|(_, layer)| layer)
            .collect()
    }

    /// What the layer at `index` does in this context: decides the value, is overridden,
    /// is kept because every later line adds to it, or isn't read at all (spec §5).
    pub fn role(&self, index: usize) -> Role {
        if let Some(reason) = &self.layers[index].skipped {
            return Role::NotRead(reason.clone());
        }
        // This layer isn't skipped, so at least one layer applies, and the winner exists.
        let winner = self
            .winner_index()
            .expect("a layer that isn't skipped means there is a winner");
        if index == winner {
            return Role::Decides;
        }
        // The layers read after this one, up to and including the winner. Skipped ones
        // aren't read, so they neither keep nor replace anything.
        let kept = self.layers[index + 1..=winner]
            .iter()
            .filter(|layer| layer.skipped.is_none())
            .all(|layer| matches!(layer.effect, Effect::Adds { .. }));
        if kept {
            Role::AddedTo
        } else {
            Role::Overridden
        }
    }

    /// The layer that replaced the value the one at `index` left: the first one read after
    /// it that doesn't just add to it. `None` when its part is still in the value.
    pub fn replaced_by(&self, index: usize) -> Option<&Layer> {
        self.layers[index + 1..]
            .iter()
            .find(|layer| layer.skipped.is_none() && layer.effect.is_replaces())
    }

    /// Where the winner is in `layers`.
    fn winner_index(&self) -> Option<usize> {
        // `rposition` searches from the end, so it finds the last layer that applies.
        self.layers
            .iter()
            .rposition(|layer| layer.skipped.is_none())
    }

    /// The value this context sees: the winner's, or `None` if the winner unsets it or
    /// no layer applies.
    pub fn resolved(&self) -> Option<&RawText> {
        // `and_then` carries on only when there was a winner; `as_ref` turns
        // `&Option<RawText>` into `Option<&RawText>`, borrowing instead of copying.
        self.winner().and_then(|layer| layer.value.as_ref())
    }

    /// The resolved value as text to show: [`MASK`] if sensitive and not revealed.
    pub fn shown_value(&self, revealed: bool) -> Option<Cow<'_, str>> {
        let value = self.resolved()?;
        if self.sensitive && !revealed {
            Some(Cow::Borrowed(MASK))
        } else {
            Some(value.to_string_lossy())
        }
    }
}

/// What one layer does in a context (spec §10's stack: the winner highlighted, the
/// others greyed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    /// The last line read: its value is the one the context gets.
    Decides,
    /// Read, but a line read later replaces the value (spec §5).
    Overridden,
    /// Read, and every line read after it, up to the one that decides, adds to the value
    /// rather than replacing it: its part is still in the value (spec §5).
    AddedTo,
    /// In a file this context passes over, and why.
    NotRead(SkipReason),
}

/// One place that set (or unset) a variable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layer {
    pub origin: Origin,
    /// The file, and the line when known.
    pub location: Option<Location>,
    /// The `. file` lines that led to `location`, outermost first (spec §7.2): empty when
    /// the file is read directly. Kept out of the JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<Location>,
    /// `None` means the variable is unset at this layer.
    pub value: Option<RawText>,
    pub provenance: Provenance,
    /// Why the layer may be wrong (spec §5, Doubts). Empty: as sure as its provenance.
    /// Each is said where it matters (spec §10, Values in words).
    pub doubts: Vec<Doubt>,
    /// `Some(why)` when this context doesn't read the layer at all, e.g. because
    /// `~/.bash_profile` exists. A skipped layer stays in the stack so the user can see
    /// it was passed over (spec §5).
    pub skipped: Option<SkipReason>,
    /// What its line does to the value before it (spec §5). Kept out of the JSON when it
    /// replaces it, which every layer but a startup file's edit does.
    #[serde(default, skip_serializing_if = "Effect::is_replaces")]
    pub effect: Effect,
}

impl Layer {
    /// Whether the layer may be wrong: it has at least one doubt.
    pub fn has_doubts(&self) -> bool {
        !self.doubts.is_empty()
    }

    /// Whether the layer's line is sure to run. Doubts about its value don't count.
    pub fn sure_to_run(&self) -> bool {
        self.skipped.is_none()
            && !self.doubts.iter().any(|doubt| {
                matches!(
                    doubt,
                    Doubt::MayNotRun(_)
                        | Doubt::ReadConditionally { .. }
                        | Doubt::AfterReturn { .. }
                )
            })
    }
}

/// What a layer does to the value before it (spec §5; §7.1 calls these a replacement and
/// an edit).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    /// Sets the value outright, or unsets it. Also every layer that wasn't read from a
    /// line, such as an observed one.
    #[default]
    Replaces,
    /// `before$NAME after`, the name used once: keeps the earlier value and adds `before`
    /// in front of it and `after` behind it.
    Adds { before: RawText, after: RawText },
}

impl Effect {
    /// For serde's `skip_serializing_if`, which passes a reference.
    pub fn is_replaces(&self) -> bool {
        matches!(self, Effect::Replaces)
    }
}

/// Why a layer may be wrong. A fact with its data; the front ends word it (spec §5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Doubt {
    /// Whether the line runs isn't known: it depends on this.
    MayNotRun(Condition),
    /// The `. file` line at `at` that read this file may not run: it depends on
    /// `condition` (spec §7.2).
    ReadConditionally { at: Location, condition: Condition },
    /// A `return` at `at`, inside `condition`, may have ended the file before this line
    /// (spec §7.2). Also for the files read after it.
    AfterReturn { at: Location, condition: Condition },
    /// A plain assignment (no `export`): it reaches the environment only if the name was
    /// exported already, as these places in another source suggest (spec §7.2).
    MayNotReachEnvironment(Vec<Location>),
    /// Parts of the value are only known when the file runs.
    PartlyKnown(Vec<Unknown>),
    /// The value was filled in from these earlier lines, so it is only as good as they
    /// are. The weakest doubt: nothing in the value is unknown.
    FromOtherLines(Vec<Location>),
    /// Which of these files is read last, so wins, depends on the language setting: bash
    /// sorts `/etc/profile.d/*.sh` by `LC_COLLATE` (spec §7.1). In reading order.
    OrderByLanguage(Vec<RawText>),
    /// An earlier `. file` wasn't read (its path isn't known, too deep, a loop, not
    /// readable), and it may change a variable this value uses. The file as written.
    AfterUnfollowed(RawText),
}

/// What a line's running depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Condition {
    /// Inside `if` ... `fi`.
    If,
    /// Inside `case` ... `esac`.
    Case,
    /// Inside a loop (`for`, `while`, `until`, `select`).
    Loop,
    /// Inside `{` ... `}`, usually a function's body: runs only if it is called.
    Braces,
    /// After `&&` or `||`: runs only if the command before succeeds (or fails).
    AndOr,
}

/// A part of a value that is only known when the file runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unknown {
    /// A variable the login sets, whose value isn't known here (`$PATH`).
    FromLogin(RawText),
    /// A variable no file read here sets (`$XDG_CACHE_HOME`): it may be set elsewhere,
    /// or not at all.
    Unseen(RawText),
    /// Something only running the shell gives (`$(command)`, `$1`, `~user`), as written.
    Runtime(RawText),
}

/// Why a context passes over a file it could read. A fact, not a sentence: the front
/// ends word it (spec §5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkipReason {
    /// bash reads only the first file of `among` that exists, and that is
    /// `read_instead` (e.g. `~/.bash_profile` over `~/.profile`).
    NotFirstExisting {
        read_instead: RawText,
        among: Vec<RawText>,
    },
    /// An `environment.d` file of the same name in a folder that takes precedence wins.
    ReplacedBy { winner: RawText },
    /// An `environment.d` file linked to `/dev/null`: turned off on purpose.
    TurnedOff,
    /// An interactive check at `at` (`case $- in *i*) ;; *) return;; esac`) stops the
    /// file here, and this shell isn't interactive (spec §7.2).
    NotInteractive { at: Location },
    /// Inside a folder check (spec §7.2) for `path`, which isn't there: the `if` at `at`
    /// doesn't run the lines in its first branch.
    NoFolder { path: RawText, at: Location },
    /// In the `else` of a folder check for `path`, which is there: the `if` at `at` runs
    /// its first branch instead.
    FolderThere { path: RawText, at: Location },
    /// Inside a check that the list `name` doesn't have `entry` (spec §7.2), and it has:
    /// the `if` at `at` doesn't run its lines.
    InListAlready {
        entry: RawText,
        name: RawText,
        at: Location,
    },
}

/// A file, and a line in it (counted from 1) when known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub file: RawText,
    pub line: Option<u32>,
}

/// What kind of place a layer comes from. More are added as collectors need them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    /// `/etc/environment`.
    SystemEnvironmentFile,
    /// Another file PAM reads in the same format (`envfile=`), e.g. `/etc/default/locale`.
    PamEnvFile,
    /// `/etc/security/pam_env.conf` or `~/.pam_environment` (a format not parsed in v1).
    PamEnvConf,
    /// systemd's `environment.d` folders.
    EnvironmentD,
    /// `/etc/profile`, `/etc/profile.d/*`, `~/.profile`, `~/.bash_profile`.
    Profile,
    /// `~/.bashrc` and the system-wide bashrc.
    Bashrc,
    /// The login itself, before the first startup file is read (`HOME`, `PATH`).
    Login,
    /// Handed down from the parent process; where it was set first is not known.
    ProcessInherited,
    /// Set on the command line that started the process (`NAME=value command`).
    CommandLine,
}

/// Whose a startup file is, by where it is and nothing else (spec §10, By place).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Owner {
    /// In the account's home folder.
    Yours,
    /// Outside it, directly in `/etc` or named by the platform manifest.
    System,
    /// Any other file outside it: in a drop-in folder, or read by another file.
    App,
}

/// Which program reads a group of startup files (spec §7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reader {
    /// bash as a login shell (`bash -l`).
    LoginShell,
    /// PAM's `pam_env`, at login.
    Pam,
    /// The systemd user session (`environment.d`).
    EnvironmentD,
}

/// What a view leaves out, said plainly (spec §4, M4's flat view).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotShown {
    /// A new terminal also inherits what the desktop and the login set (shown from M6).
    InheritedFromDesktopAndLogin,
    /// Nothing: a server seen as its SSH login has no desktop, and logging in there starts
    /// the login shell whose files were read (spec §7.4).
    NothingForSsh,
}

/// How sure we are of a layer (spec §2.3): drives the "source unknown" label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provenance {
    /// Seen in a real environment.
    Observed,
    /// Seen being set while running the startup files (spec §7.3).
    Traced,
    /// Read from a line in a file, without running it (spec §7.2); its doubts say
    /// what may make it wrong.
    Parsed,
    /// Where the value came from is not known.
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(origin: Origin, value: Option<&str>) -> Layer {
        Layer {
            origin,
            location: None,
            via: Vec::new(),
            value: value.map(RawText::from),
            provenance: Provenance::Parsed,
            doubts: vec![],
            skipped: None,
            effect: Effect::Replaces,
        }
    }

    fn var(name: &str, layers: Vec<Layer>) -> Var {
        Var::new(RawText::from(name), layers)
    }

    /// A layer whose line adds `before` in front of the value it had.
    fn adds(value: &str, before: &str) -> Layer {
        Layer {
            effect: Effect::Adds {
                before: RawText::from(before),
                after: RawText::from(""),
            },
            ..layer(Origin::Profile, Some(value))
        }
    }

    /// Every layer's role, in order.
    fn roles(var: &Var) -> Vec<Role> {
        (0..var.layers.len()).map(|index| var.role(index)).collect()
    }

    /// Spec §5 (2026-12-14): a layer every later line adds to is kept, so its part is
    /// still in the value; one a later line replaces is overridden.
    #[test]
    fn a_layer_every_later_line_adds_to_is_kept() {
        let path = var(
            "PATH",
            vec![
                layer(Origin::Profile, Some("/usr/bin")),
                adds("/b:/usr/bin", "/b:"),
                adds("/a:/b:/usr/bin", "/a:"),
            ],
        );
        assert_eq!(roles(&path), [Role::AddedTo, Role::AddedTo, Role::Decides]);
    }

    #[test]
    fn a_replacement_in_between_overrides_what_came_before_it() {
        let path = var(
            "PATH",
            vec![
                adds("/b:/usr/bin", "/b:"),
                layer(Origin::Profile, Some("/opt/bin")),
                adds("/a:/opt/bin", "/a:"),
            ],
        );
        assert_eq!(
            roles(&path),
            [Role::Overridden, Role::AddedTo, Role::Decides]
        );
    }

    #[test]
    fn an_unset_overrides_what_came_before_it() {
        let path = var(
            "PATH",
            vec![
                layer(Origin::Profile, Some("/usr/bin")),
                layer(Origin::Profile, None),
            ],
        );
        assert_eq!(roles(&path), [Role::Overridden, Role::Decides]);
    }

    /// A file the context doesn't read can't replace anything, even with a replacement.
    #[test]
    fn a_skipped_replacement_in_between_changes_nothing() {
        let path = var(
            "PATH",
            vec![
                layer(Origin::Profile, Some("/usr/bin")),
                skipped(Origin::Profile, "/opt/bin"),
                adds("/a:/usr/bin", "/a:"),
            ],
        );
        assert_eq!(roles(&path)[0], Role::AddedTo);
        assert_eq!(roles(&path)[2], Role::Decides);
    }

    #[test]
    fn the_last_layer_wins() {
        let editor = var(
            "EDITOR",
            vec![
                layer(Origin::SystemEnvironmentFile, Some("nano")),
                layer(Origin::Profile, Some("vim")),
                layer(Origin::Bashrc, Some("hx")),
            ],
        );
        assert_eq!(editor.winner().map(|l| l.origin), Some(Origin::Bashrc));
        assert_eq!(editor.resolved(), Some(&RawText::from("hx")));
        let shadowed: Vec<_> = editor.shadowed().iter().map(|l| l.origin).collect();
        assert_eq!(shadowed, [Origin::SystemEnvironmentFile, Origin::Profile]);
    }

    #[test]
    fn an_unset_winner_resolves_to_nothing() {
        let unset = var(
            "PAGER",
            vec![
                layer(Origin::Profile, Some("less")),
                layer(Origin::Bashrc, None),
            ],
        );
        assert_eq!(unset.resolved(), None);
        assert_eq!(unset.shadowed().len(), 1);
    }

    fn skipped(origin: Origin, value: &str) -> Layer {
        Layer {
            skipped: Some(SkipReason::TurnedOff),
            ..layer(origin, Some(value))
        }
    }

    #[test]
    fn a_skipped_layer_never_wins_and_is_not_shadowed() {
        let editor = var(
            "EDITOR",
            vec![
                layer(Origin::SystemEnvironmentFile, Some("nano")),
                layer(Origin::Profile, Some("vim")),
                skipped(Origin::Profile, "hx"),
            ],
        );
        assert_eq!(editor.resolved(), Some(&RawText::from("vim")));
        let shadowed: Vec<_> = editor.shadowed().iter().map(|l| l.origin).collect();
        assert_eq!(shadowed, [Origin::SystemEnvironmentFile]);
    }

    #[test]
    fn only_skipped_layers_means_no_winner() {
        let editor = var("EDITOR", vec![skipped(Origin::Profile, "hx")]);
        assert!(editor.winner().is_none());
        assert_eq!(editor.resolved(), None);
        assert!(editor.shadowed().is_empty());
    }

    #[test]
    fn no_layers_means_no_winner_and_no_value() {
        let empty = var("EMPTY", vec![]);
        assert!(empty.winner().is_none());
        assert!(empty.shadowed().is_empty());
        assert_eq!(empty.resolved(), None);
    }

    #[test]
    fn a_single_layer_shadows_nothing() {
        let home = var("HOME", vec![layer(Origin::ProcessInherited, Some("/h"))]);
        assert!(home.shadowed().is_empty());
        assert_eq!(home.resolved(), Some(&RawText::from("/h")));
    }

    #[test]
    fn new_marks_a_password_in_a_url() {
        let url = var(
            "DATABASE_URL",
            vec![layer(Origin::Profile, Some("postgres://u:fixture-pw@h/db"))],
        );
        assert!(url.sensitive);
    }

    #[test]
    fn new_marks_sensitive_names() {
        assert!(var("API_TOKEN", vec![]).sensitive);
        assert!(!var("PATH", vec![]).sensitive);
    }

    #[test]
    fn sensitive_values_are_masked_until_revealed() {
        let token = var(
            "API_TOKEN",
            vec![layer(Origin::Profile, Some("fixture-token-123"))],
        );
        assert_eq!(token.shown_value(false).as_deref(), Some(MASK));
        assert_eq!(
            token.shown_value(true).as_deref(),
            Some("fixture-token-123")
        );
    }

    #[test]
    fn ordinary_values_are_shown() {
        let lang = var("LANG", vec![layer(Origin::Profile, Some("en_GB.UTF-8"))]);
        assert_eq!(lang.shown_value(false).as_deref(), Some("en_GB.UTF-8"));
    }

    #[test]
    fn an_unset_sensitive_value_shows_nothing_not_a_mask() {
        let token = var("API_TOKEN", vec![layer(Origin::Bashrc, None)]);
        assert_eq!(token.shown_value(false), None);
    }

    #[test]
    fn a_snapshot_survives_a_json_round_trip() {
        let snapshot = Snapshot {
            captured_at: SystemTime::UNIX_EPOCH,
            context: Context {
                host: Host::Ssh {
                    alias_or_host: "build-box".into(),
                },
                user: UserMode::Other("postgres".into()),
                source: Source::Project(RawText::from(&b"/srv/caf\xe9"[..])),
            },
            system: SystemInfo {
                distro: Some("Debian 13".into()),
                ..SystemInfo::default()
            },
            vars: vec![var(
                "PATH",
                vec![Layer {
                    origin: Origin::Profile,
                    location: Some(Location {
                        file: RawText::from("/etc/profile"),
                        line: Some(4),
                    }),
                    via: Vec::new(),
                    value: Some(RawText::from("/usr/bin:/bin")),
                    provenance: Provenance::Parsed,
                    doubts: vec![
                        Doubt::MayNotRun(Condition::If),
                        Doubt::PartlyKnown(vec![
                            Unknown::FromLogin(RawText::from("PATH")),
                            Unknown::Runtime(RawText::from("$(id -u)")),
                        ]),
                        Doubt::FromOtherLines(vec![Location {
                            file: RawText::from("/etc/profile"),
                            line: Some(2),
                        }]),
                    ],
                    skipped: None,
                    effect: Effect::Replaces,
                }],
            )],
            notes: vec![Note::File {
                file: RawText::from("/etc/sudoers"),
                note: FileNote::NotReadable {
                    error: OsError {
                        kind: OsErrorKind::PermissionDenied,
                        message: "Permission denied (os error 13)".into(),
                    },
                },
            }],
        };
        let json = serde_json::to_string(&snapshot).unwrap();
        let back: Snapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(back, snapshot);
    }

    #[test]
    fn snapshot_finds_a_var_by_name() {
        let snapshot = Snapshot {
            captured_at: SystemTime::UNIX_EPOCH,
            context: Context {
                host: Host::Local,
                user: UserMode::Current,
                source: Source::Desktop,
            },
            system: SystemInfo::default(),
            vars: vec![var("A", vec![]), var("B", vec![])],
            notes: vec![],
        };
        let b = RawText::from("B");
        assert_eq!(snapshot.var(&b).map(|v| &v.name), Some(&b));
        assert!(snapshot.var(&RawText::from("C")).is_none());
    }
}
