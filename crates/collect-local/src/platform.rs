//! Platform manifests: what each distro's readers read, in what order and format, and
//! how to recognise the distro (spec §3). One XML file per distro in `platforms/`.
//!
//! Read in two steps, as the spec says: serde into strict types (an unknown element or
//! attribute, or a value outside an enum, is refused), then [`Platform::validate`] for
//! what types can't say. A manifest only describes: each rule kind's behaviour is in
//! Rust, in the readers.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

use enviromentat_core::model::{
    Checked as CheckedHow, Consequence, Differs, FileNote, Found, LineNote, Near, NotSupported,
    Rules,
};
use enviromentat_core::startup::{Statement, shell};
use quick_xml::events::Event;
use serde::Deserialize;

use crate::startup::LOGIN_NAMES;

/// The manifest format this build reads. A manifest saying another is refused before
/// anything else is read, rather than misread (spec §3, Versioned).
pub const FORMAT: u32 = 1;

/// The manifests compiled into the app (spec §3, Built in for v1). The test suite loads
/// every one, so a broken manifest fails the build, not a user's run.
const BUILT_IN: &[(&str, &str)] = &[
    ("ubuntu.xml", include_str!("../../../platforms/ubuntu.xml")),
    (
        "linuxmint.xml",
        include_str!("../../../platforms/linuxmint.xml"),
    ),
];

/// Every built-in manifest, read and checked.
///
/// # Panics
/// If one doesn't load: impossible in a build whose tests pass, since a test loads them all.
pub fn built_in() -> Vec<Platform> {
    BUILT_IN
        .iter()
        .map(|(file, text)| {
            Platform::load(text).unwrap_or_else(|error| panic!("platforms/{file}: {error}"))
        })
        .collect()
}

/// One distro's manifest.
//
// Serde names: `@name` is an XML attribute, a plain name a child element, and
// `$value` the children in document order whatever their names (an enum says which
// names are allowed). `deny_unknown_fields` refuses anything not named here.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Platform {
    /// Short and stable, as in the file name: `ubuntu`, `linuxmint`.
    #[serde(rename = "@id")]
    pub id: String,
    /// For people: "Ubuntu", "Linux Mint".
    #[serde(rename = "@name")]
    pub name: String,
    #[serde(rename = "@format")]
    pub format: u32,
    pub detect: Detect,
    #[serde(default)]
    pub checked: Vec<Checked>,
    #[serde(default, rename = "reader")]
    pub readers: Vec<Reader>,
}

/// When this manifest applies: every attribute must hold (spec §12).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Detect {
    /// `ID` in `/etc/os-release`.
    #[serde(rename = "@os-release-id")]
    pub os_release_id: String,
    #[serde(rename = "@init")]
    pub init: Init,
    /// The account's shell in `/etc/passwd`.
    #[serde(rename = "@login-shell")]
    pub login_shell: String,
}

/// The init system, process 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Init {
    Systemd,
}

impl Init {
    /// The name process 1 has when this is the init system (`/proc/1/comm`).
    pub fn process_name(self) -> &'static str {
        match self {
            Init::Systemd => "systemd",
        }
    }
}

/// A release the rules were checked against (spec §3: each distro says how it was
/// checked). Releases not listed are read with the same rules, labelled "not checked".
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checked {
    /// `VERSION_ID` in `/etc/os-release`: `24.04`, `22.3`.
    #[serde(rename = "@release")]
    pub release: String,
    #[serde(rename = "@how")]
    pub how: How,
    /// The fixtures the tests check the rules against, from the repository's root.
    #[serde(rename = "@fixtures")]
    pub fixtures: String,
}

/// How a release was checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum How {
    /// On a real machine running it, by the maintainer.
    RealMachine,
    /// Contributed, against fixtures only.
    Fixtures,
}

/// One program that reads startup files, and its rules in the order it reads.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reader {
    #[serde(rename = "@name")]
    pub name: ReaderName,
    /// The format of the files it reads, unless a file says otherwise.
    #[serde(rename = "@format")]
    pub format: Option<Format>,
    #[serde(default, rename = "$value")]
    pub rules: Vec<Rule>,
}

/// The readers the app knows (spec §7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReaderName {
    LoginShell,
    /// bash in a new terminal window, which isn't a login shell (spec §12).
    TerminalWindow,
    Pam,
    EnvironmentD,
}

/// File formats, one parser each (spec §7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    Shell,
    PamEnv,
    PamEnvConf,
    EnvironmentD,
}

/// The vocabulary (spec §3): small and fixed. A distro that needs another rule needs a
/// new kind here, with its behaviour in Rust and tests.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rule {
    File(File),
    Glob(Glob),
    FirstExisting(FirstExisting),
    SetsNothing(SetsNothing),
    MergedFolders(MergedFolders),
    RunsPrograms(RunsPrograms),
}

/// One file, read if it exists.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    #[serde(rename = "@path")]
    pub path: String,
    /// Overrides the reader's format.
    #[serde(rename = "@format")]
    pub format: Option<Format>,
    #[serde(rename = "@via")]
    pub via: Option<Via>,
}

/// Why a reader reads a file that isn't one of its defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Via {
    /// Named by a pam.d line's `envfile=` option.
    Envfile,
}

/// Every file in one folder matching `*<suffix>`, in a sort order.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Glob {
    /// `<folder>/*<suffix>`: one `*`, at the start of the last part (checked by
    /// `validate`).
    #[serde(rename = "@path")]
    pub path: String,
    #[serde(rename = "@order")]
    pub order: Order,
    /// Read only if the file before this rule mentions this text (detect, don't assume).
    #[serde(rename = "@if-file-mentions")]
    pub if_file_mentions: Option<String>,
}

/// How the files a glob finds are sorted (spec §7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Order {
    /// Byte by byte (systemd).
    Bytes,
    /// By the language setting (bash's globs); the app sorts by bytes and says so.
    Language,
}

/// Only the first of these that exists is read; the others are shown as skipped.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirstExisting {
    #[serde(default, rename = "file")]
    pub files: Vec<File>,
}

/// A file known to set no variables, so not followed when a shell file sources it
/// (spec §7.2).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetsNothing {
    #[serde(rename = "@path")]
    pub path: String,
}

/// Folders read as one list sorted by file name, highest precedence first: a name in a
/// higher folder replaces the same name lower down, a link to `/dev/null` turns a file
/// off (systemd's `environment.d`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergedFolders {
    #[serde(rename = "@suffix")]
    pub suffix: String,
    #[serde(default, rename = "$value")]
    pub folders: Vec<MergedFolder>,
}

/// One folder of [`MergedFolders`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MergedFolder {
    Folder(Folder),
    /// Under the user manager's `XDG_CONFIG_HOME` (asked, not assumed: spec §12), so no
    /// path holds a `$`.
    ConfigHomeFolder(Folder),
}

/// A folder, by path.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Folder {
    #[serde(rename = "@path")]
    pub path: String,
}

/// Folders of programs that add settings no file shows: each gets a note (spec §7.1).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunsPrograms {
    #[serde(default, rename = "$value")]
    pub entries: Vec<ProgramsEntry>,
}

/// One entry of [`RunsPrograms`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProgramsEntry {
    Folder(Folder),
    /// A program in one of the folders that reads the folders of the [`MergedFolders`]
    /// before it (systemd's own generator): what it adds is shown already, so no note.
    ReadsTheAbove(Folder),
}

/// Why a manifest wasn't loaded.
#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("no <platform format=\"…\"> at the start: {0}")]
    NoFormat(String),
    #[error("format {found} is not one this build reads (it reads {FORMAT})")]
    UnknownFormat { found: String },
    #[error("{0}")]
    Xml(#[from] quick_xml::DeError),
    #[error("{}", list(.0))]
    Invalid(Vec<Problem>),
}

fn list(problems: &[Problem]) -> String {
    problems
        .iter()
        .map(Problem::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Something types can't say, found by [`Platform::validate`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("id \"{0}\" isn't lower-case letters, digits and dashes")]
    BadId(String),
    #[error("the name is empty")]
    NoName,
    #[error("no <checked> release: say how the rules were checked")]
    NothingChecked,
    #[error("reader {0:?} appears twice")]
    ReaderTwice(ReaderName),
    #[error("\"{0}\" isn't an absolute path or one under ~/, or has . , .. or $ in it")]
    BadPath(String),
    #[error("\"{0}\" in <config-home-folder> must be relative, with no . , .. or $")]
    BadConfigHomePath(String),
    #[error("glob \"{0}\" isn't <folder>/*<suffix>")]
    BadGlob(String),
    #[error("\"{0}\" has no format: give it one, or its reader")]
    NoFormat(String),
    #[error("\"{0}\": via=\"envfile\" is for pam-env files")]
    ViaNotPamEnv(String),
    #[error("glob \"{0}\": if-file-mentions needs a file rule just before it")]
    MentionsNoFile(String),
    #[error("<first-existing> needs two files or more")]
    FirstExistingTooShort,
    #[error("<sets-nothing path=\"{0}\">: only in a shell reader, with an absolute path")]
    BadSetsNothing(String),
    #[error("<merged-folders>: needs a suffix and at least one folder")]
    EmptyMergedFolders,
    #[error("<runs-programs>: needs at least one folder")]
    EmptyRunsPrograms,
    #[error("<reads-the-above path=\"{0}\">: not in one of the folders before it")]
    ReadsTheAboveOutside(String),
    #[error("<reads-the-above>: no <merged-folders> before it in this reader")]
    NothingAbove,
}

impl Platform {
    /// Reads a manifest and checks it: the format version first, then the strict types,
    /// then [`Platform::validate`].
    pub fn load(text: &str) -> Result<Platform, ManifestError> {
        let found = format_of(text)?;
        if found != FORMAT.to_string() {
            return Err(ManifestError::UnknownFormat { found });
        }
        let platform: Platform = quick_xml::de::from_str(text)?;
        let problems = platform.validate();
        if problems.is_empty() {
            Ok(platform)
        } else {
            Err(ManifestError::Invalid(problems))
        }
    }

    /// What types can't say (spec §3): paths absolute or under `~/`, globs of the one
    /// shape the readers handle, every file with a format, rules in places where they
    /// mean something. Every problem is listed, not only the first.
    pub fn validate(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        let id_ok = !self.id.is_empty()
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !id_ok {
            problems.push(Problem::BadId(self.id.clone()));
        }
        if self.name.trim().is_empty() {
            problems.push(Problem::NoName);
        }
        if self.checked.is_empty() {
            problems.push(Problem::NothingChecked);
        }
        let mut seen = HashSet::new();
        for reader in &self.readers {
            if !seen.insert(reader.name) {
                problems.push(Problem::ReaderTwice(reader.name));
            }
            reader.validate(&mut problems);
        }
        problems
    }
}

impl Reader {
    fn validate(&self, problems: &mut Vec<Problem>) {
        let mut merged: Option<&MergedFolders> = None;
        for (index, rule) in self.rules.iter().enumerate() {
            match rule {
                Rule::File(file) => self.check_file(file, problems),
                Rule::Glob(glob) => {
                    if !glob_ok(&glob.path) {
                        problems.push(Problem::BadGlob(glob.path.clone()));
                    }
                    if self.format.is_none() {
                        problems.push(Problem::NoFormat(glob.path.clone()));
                    }
                    let after_file = index > 0 && matches!(self.rules[index - 1], Rule::File(_));
                    if glob.if_file_mentions.is_some() && !after_file {
                        problems.push(Problem::MentionsNoFile(glob.path.clone()));
                    }
                }
                Rule::FirstExisting(first) => {
                    if first.files.len() < 2 {
                        problems.push(Problem::FirstExistingTooShort);
                    }
                    for file in &first.files {
                        self.check_file(file, problems);
                    }
                }
                Rule::SetsNothing(sets) => {
                    if self.format != Some(Format::Shell) || !sets.path.starts_with('/') {
                        problems.push(Problem::BadSetsNothing(sets.path.clone()));
                    } else if !path_ok(&sets.path) {
                        problems.push(Problem::BadPath(sets.path.clone()));
                    }
                }
                Rule::MergedFolders(folders) => {
                    if folders.suffix.is_empty() || folders.folders.is_empty() {
                        problems.push(Problem::EmptyMergedFolders);
                    }
                    if self.format.is_none() {
                        problems.push(Problem::NoFormat(format!("*{}", folders.suffix)));
                    }
                    for folder in &folders.folders {
                        match folder {
                            MergedFolder::Folder(f) if !path_ok(&f.path) => {
                                problems.push(Problem::BadPath(f.path.clone()));
                            }
                            MergedFolder::ConfigHomeFolder(f) if !relative_ok(&f.path) => {
                                problems.push(Problem::BadConfigHomePath(f.path.clone()));
                            }
                            _ => {}
                        }
                    }
                    merged = Some(folders);
                }
                Rule::RunsPrograms(programs) => check_programs(programs, merged, problems),
            }
        }
    }

    fn check_file(&self, file: &File, problems: &mut Vec<Problem>) {
        if !path_ok(&file.path) {
            problems.push(Problem::BadPath(file.path.clone()));
        }
        let format = file.format.or(self.format);
        if format.is_none() {
            problems.push(Problem::NoFormat(file.path.clone()));
        }
        if file.via.is_some() && format != Some(Format::PamEnv) {
            problems.push(Problem::ViaNotPamEnv(file.path.clone()));
        }
    }
}

fn check_programs(
    programs: &RunsPrograms,
    merged: Option<&MergedFolders>,
    problems: &mut Vec<Problem>,
) {
    let folders: Vec<&str> = programs
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ProgramsEntry::Folder(f) => Some(f.path.as_str()),
            ProgramsEntry::ReadsTheAbove(_) => None,
        })
        .collect();
    if folders.is_empty() {
        problems.push(Problem::EmptyRunsPrograms);
    }
    for entry in &programs.entries {
        match entry {
            ProgramsEntry::Folder(f) if !path_ok(&f.path) => {
                problems.push(Problem::BadPath(f.path.clone()));
            }
            ProgramsEntry::ReadsTheAbove(f) => {
                if merged.is_none() {
                    problems.push(Problem::NothingAbove);
                }
                let parent = f.path.rsplit_once('/').map(|(parent, _)| parent);
                if !path_ok(&f.path) || !parent.is_some_and(|p| folders.contains(&p)) {
                    problems.push(Problem::ReadsTheAboveOutside(f.path.clone()));
                }
            }
            ProgramsEntry::Folder(_) => {}
        }
    }
}

/// An absolute path, or one under `~/`, with no `.`, `..` or empty parts and no `$`: a
/// manifest names places, it never builds them.
fn path_ok(path: &str) -> bool {
    let rest = if let Some(rest) = path.strip_prefix("~/") {
        rest
    } else if let Some(rest) = path.strip_prefix('/') {
        rest
    } else {
        return false;
    };
    relative_ok(rest)
}

/// A relative path with no `.`, `..` or empty parts and no `$` or `*`.
fn relative_ok(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['$', '*'])
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// `<folder>/*<suffix>`: the folder a valid path, the last part a `*` and a suffix with
/// no other wildcard (`/etc/profile.d/*.sh`). The one shape the readers handle.
fn glob_ok(path: &str) -> bool {
    let Some((folder, name)) = path.rsplit_once('/') else {
        return false;
    };
    let Some(suffix) = name.strip_prefix('*') else {
        return false;
    };
    path_ok(folder) && !suffix.contains(['*', '?', '[', '/', '$'])
}

/// The root element's `format` attribute, read before anything else so a manifest in a
/// format this build doesn't know is refused, never misread as an error in its contents.
fn format_of(text: &str) -> Result<String, ManifestError> {
    let mut reader = quick_xml::Reader::from_str(text);
    loop {
        match reader.read_event() {
            Ok(Event::Start(start) | Event::Empty(start)) => {
                if start.name().as_ref() != "platform" {
                    return Err(ManifestError::NoFormat(
                        "the first element isn't <platform>".to_string(),
                    ));
                }
                let attribute = start
                    .try_get_attribute("format")
                    .map_err(|error| ManifestError::NoFormat(error.to_string()))?
                    .ok_or_else(|| ManifestError::NoFormat("no format attribute".to_string()))?;
                let value = attribute
                    // The manifests declare no XML version: 1.0, XML's default.
                    .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                    .map_err(|error| ManifestError::NoFormat(error.to_string()))?;
                return Ok(value.into_owned());
            }
            Ok(Event::Eof) => {
                return Err(ManifestError::NoFormat("no elements".to_string()));
            }
            Ok(_) => {}
            Err(error) => return Err(ManifestError::NoFormat(error.to_string())),
        }
    }
}

/// Why a file can't be listed as `<sets-nothing>`: the first line found that could
/// change the environment (spec §3, §7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SetsSomething {
    #[error("line {0}: not parsed past here, so the rest can't be vouched for")]
    NotParsedToEnd(u32),
    #[error("line {0}: an exported assignment")]
    Exported(u32),
    #[error("line {0}: an assignment to a name the login sets")]
    LoginName(u32),
    #[error("line {0}: `set -a`, which exports every assignment after it")]
    ExportsAll(u32),
    #[error("line {0}: an `export`")]
    Export(u32),
    #[error("line {0}: an `unset` of a name the file didn't set itself earlier")]
    Unset(u32),
    #[error("line {0}: reads another file")]
    ReadsAFile(u32),
}

/// Checks that a shell file sets no variables and reads no other file, as a
/// `<sets-nothing>` entry claims (spec §3). A plain assignment to a name the login doesn't
/// set is a shell variable, accepted; an `unset` of one the file set itself is tidying up.
/// Function bodies count only where the file calls them (spec §7.2, Functions).
///
/// Fails safe: a `for` loop's variable isn't recorded as set by the file, so unsetting it
/// (`for i in …; done; unset i`) fails the check though it is tidying up.
pub fn check_sets_nothing(text: &[u8]) -> Result<(), SetsSomething> {
    let parsed = shell::parse(text);
    for note in &parsed.notes {
        if let FileNote::Line {
            line,
            note:
                LineNote::Ignored {
                    consequence: Consequence::RestOfFileLeftOut,
                    ..
                },
        } = note
        {
            return Err(SetsSomething::NotParsedToEnd(*line));
        }
    }
    // Borrowed from `parsed`, which lives to the end of the function.
    let mut set_here: HashSet<&[u8]> = HashSet::new();
    for statement in &parsed.statements {
        match statement {
            Statement::Assign {
                exported: true,
                line,
                ..
            } => return Err(SetsSomething::Exported(*line)),
            Statement::Assign { name, line, .. } => {
                if LOGIN_NAMES
                    .iter()
                    .any(|login| login.as_bytes() == name.as_slice())
                {
                    return Err(SetsSomething::LoginName(*line));
                }
                set_here.insert(name);
            }
            // It would export what the file that reads it sets later.
            Statement::ExportAll { on: true, line, .. } => {
                return Err(SetsSomething::ExportsAll(*line));
            }
            Statement::Export { line, .. } => return Err(SetsSomething::Export(*line)),
            Statement::Unset { name, line, .. } if !set_here.contains(name.as_slice()) => {
                return Err(SetsSomething::Unset(*line));
            }
            Statement::Source { line, .. } => return Err(SetsSomething::ReadsAFile(*line)),
            Statement::Unset { .. }
            | Statement::Eval { .. }
            | Statement::ExportAll { on: false, .. }
            | Statement::InteractiveCheck { .. }
            | Statement::FolderCheck { .. }
            | Statement::ListCheck { .. }
            | Statement::Return { .. }
            | Statement::Branches(_) => {}
        }
    }
    Ok(())
}

impl fmt::Display for ReaderName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ReaderName::LoginShell => "login-shell",
            ReaderName::TerminalWindow => "terminal-window",
            ReaderName::Pam => "pam",
            ReaderName::EnvironmentD => "environment-d",
        })
    }
}

/// The manifest whose detection rule matches what was found, with how its rules were
/// checked for the release found (spec §12). Every fact is compared exactly: a distro
/// built on another, or a shell at another path, is not supported until a manifest says
/// so. A fact not found matches nothing.
pub fn detect(found: &Found, platforms: Vec<Platform>) -> Result<(Platform, Rules), NotSupported> {
    let mut near = None;
    for platform in platforms {
        if found.id.as_deref() != Some(platform.detect.os_release_id.as_str()) {
            continue;
        }
        let mut differs = Vec::new();
        let init = platform.detect.init.process_name();
        if found.init.as_deref() != Some(init) {
            differs.push(Differs::Init {
                expected: init.to_string(),
                found: found.init.clone(),
            });
        }
        if found.shell.as_deref() != Some(platform.detect.login_shell.as_str()) {
            differs.push(Differs::Shell {
                expected: platform.detect.login_shell.clone(),
                found: found.shell.clone(),
            });
        }
        if differs.is_empty() {
            let rules = rules(&platform, found.release.as_deref());
            return Ok((platform, rules));
        }
        near = Some(Near {
            platform: platform.name.clone(),
            differs,
        });
    }
    Err(NotSupported {
        found: Box::new(found.clone()),
        near,
    })
}

/// The home folder of a fixture tree's made-up account (spec §13): the first one its
/// `etc/passwd` lists. With none, `/`, which no account there has, so detection finds no
/// login shell and says so.
pub fn fixture_home(tree: &Path) -> PathBuf {
    let bytes = std::fs::read(tree.join("etc/passwd")).unwrap_or_default();
    String::from_utf8_lossy(&bytes)
        .lines()
        .find_map(|line| line.split(':').nth(5))
        .map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

/// A claim of a manifest that its fixture tree doesn't bear out (spec §3, `manifest
/// check`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Claim {
    #[error("<sets-nothing path=\"{0}\">: not in the tree")]
    SetsNothingMissing(String),
    #[error("<sets-nothing path=\"{path}\">: {found}")]
    SetsSomething { path: String, found: SetsSomething },
    #[error("<reads-the-above path=\"{0}\">: not in the tree")]
    ProgramMissing(String),
    /// What was found, and what differs, for the not-supported words.
    #[error("the tree isn't detected as this manifest")]
    NotDetected(Box<NotSupported>),
    #[error(
        "the tree's release {} isn't one <checked> lists",
        .0.as_deref().unwrap_or("(none: no VERSION_ID)")
    )]
    ReleaseNotChecked(Option<String>),
}

/// Checks what `platform` claims against the fixture tree at `tree` (spec §3): each
/// `<sets-nothing>` file is there and sets nothing, each `<reads-the-above>` program is
/// there, the tree is detected as this manifest, and its release is one `<checked>`
/// lists. Every claim not borne out is listed. The test suite and `manifest check` both
/// call this, so they can't drift apart.
pub fn check_against(platform: &Platform, tree: &Path) -> Vec<Claim> {
    let mut claims = Vec::new();
    let in_tree = |path: &str| tree.join(path.trim_start_matches('/'));
    for rule in platform.readers.iter().flat_map(|reader| &reader.rules) {
        match rule {
            Rule::SetsNothing(sets) => match std::fs::read(in_tree(&sets.path)) {
                Err(_) => claims.push(Claim::SetsNothingMissing(sets.path.clone())),
                Ok(text) => {
                    if let Err(found) = check_sets_nothing(&text) {
                        claims.push(Claim::SetsSomething {
                            path: sets.path.clone(),
                            found,
                        });
                    }
                }
            },
            Rule::RunsPrograms(programs) => {
                for entry in &programs.entries {
                    if let ProgramsEntry::ReadsTheAbove(program) = entry
                        && !in_tree(&program.path).exists()
                    {
                        claims.push(Claim::ProgramMissing(program.path.clone()));
                    }
                }
            }
            _ => {}
        }
    }
    let found = crate::system::found(tree, &fixture_home(tree));
    // Only this manifest is offered, so a match can only be this one.
    if let Err(refused) = detect(&found, vec![platform.clone()]) {
        claims.push(Claim::NotDetected(Box::new(refused)));
    }
    if rules(platform, found.release.as_deref()).checked == CheckedHow::NotChecked {
        claims.push(Claim::ReleaseNotChecked(found.release));
    }
    claims
}

/// Which rules these are, and how they were checked for `release` (spec §3): a release
/// not in the manifest's `<checked>` list, or none found, is "not checked".
pub fn rules(platform: &Platform, release: Option<&str>) -> Rules {
    let listed = platform
        .checked
        .iter()
        .find(|checked| Some(checked.release.as_str()) == release);
    Rules {
        platform: platform.name.clone(),
        release: release.map(str::to_string),
        checked: match listed.map(|checked| checked.how) {
            Some(How::RealMachine) => CheckedHow::RealMachine,
            Some(How::Fixtures) => CheckedHow::Fixtures,
            None => CheckedHow::NotChecked,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fixture_trees_account_says_its_home() {
        let tree = crate::test_support::FakeTree::new("fixture-home");
        assert_eq!(fixture_home(&tree.root), Path::new("/"));
        tree.write("/etc/passwd", b"ann:x:1000:1000::/home/ann:/bin/bash\n");
        assert_eq!(fixture_home(&tree.root), Path::new("/home/ann"));
    }

    /// A small valid manifest, with `body` inside `<platform>` after `<detect>` and
    /// `<checked>`.
    fn manifest(body: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!-- a comment before the root -->
<platform id="test" name="Test" format="1">
  <detect os-release-id="test" init="systemd" login-shell="/bin/bash"/>
  <checked release="1" how="fixtures" fixtures="fixtures/test"/>
  {body}
</platform>"#
        )
    }

    fn problems(body: &str) -> Vec<Problem> {
        match Platform::load(&manifest(body)) {
            Err(ManifestError::Invalid(problems)) => problems,
            other => panic!("expected problems, got {other:?}"),
        }
    }

    fn xml_error(body: &str) -> String {
        match Platform::load(&manifest(body)) {
            Err(ManifestError::Xml(error)) => error.to_string(),
            other => panic!("expected an XML error, got {other:?}"),
        }
    }

    /// What a stock Mint 22.3 desktop shows detection.
    fn mint_found() -> Found {
        Found {
            distro: Some("Linux Mint 22.3".to_string()),
            id: Some("linuxmint".to_string()),
            release: Some("22.3".to_string()),
            init: Some("systemd".to_string()),
            shell: Some("/bin/bash".to_string()),
        }
    }

    #[test]
    fn detection_matches_on_all_three_and_labels_the_release() {
        let (platform, rules) = detect(&mint_found(), built_in()).unwrap();
        assert_eq!(platform.id, "linuxmint");
        assert_eq!(rules.platform, "Linux Mint");
        assert_eq!(rules.checked, CheckedHow::RealMachine);

        let later = Found {
            release: Some("27".to_string()),
            ..mint_found()
        };
        let (_, rules) = detect(&later, built_in()).unwrap();
        assert_eq!(rules.release.as_deref(), Some("27"));
        assert_eq!(rules.checked, CheckedHow::NotChecked);

        let no_release = Found {
            release: None,
            ..mint_found()
        };
        assert_eq!(
            detect(&no_release, built_in()).unwrap().1.checked,
            CheckedHow::NotChecked
        );
    }

    #[test]
    fn another_distro_is_not_supported_even_one_built_on_ubuntu() {
        for id in [Some("pop"), Some("debian"), Some("Ubuntu"), None] {
            let found = Found {
                id: id.map(str::to_string),
                ..mint_found()
            };
            let refused = detect(&found, built_in()).unwrap_err();
            assert_eq!(*refused.found, found);
            assert_eq!(refused.near, None, "{id:?}");
        }
    }

    #[test]
    fn a_known_distro_without_systemd_or_bash_says_what_differs() {
        let found = Found {
            id: Some("ubuntu".to_string()),
            init: Some("init".to_string()),
            shell: Some("/usr/bin/bash".to_string()),
            ..mint_found()
        };
        let refused = detect(&found, built_in()).unwrap_err();
        assert_eq!(
            refused.near,
            Some(Near {
                platform: "Ubuntu".to_string(),
                differs: vec![
                    Differs::Init {
                        expected: "systemd".to_string(),
                        found: Some("init".to_string()),
                    },
                    Differs::Shell {
                        expected: "/bin/bash".to_string(),
                        found: Some("/usr/bin/bash".to_string()),
                    },
                ],
            })
        );
        let no_shell = Found {
            shell: None,
            ..mint_found()
        };
        let refused = detect(&no_shell, built_in()).unwrap_err();
        let near = refused.near.unwrap();
        assert_eq!(
            near.differs,
            [Differs::Shell {
                expected: "/bin/bash".to_string(),
                found: None,
            }]
        );
    }

    #[test]
    fn no_two_built_in_manifests_detect_the_same_id() {
        let platforms = built_in();
        let ids: HashSet<&str> = platforms
            .iter()
            .map(|p| p.detect.os_release_id.as_str())
            .collect();
        assert_eq!(ids.len(), platforms.len());
    }

    #[test]
    fn every_built_in_manifest_loads() {
        let platforms = built_in();
        assert_eq!(platforms.len(), BUILT_IN.len());
        for platform in &platforms {
            assert!(!platform.readers.is_empty(), "{}", platform.id);
        }
    }

    /// Mint 22.3 is built on Ubuntu 24.04 and reads the same packages' files the same way, so
    /// its manifest says so (spec §3). If either changes, this makes the change a decision.
    #[test]
    fn mint_reads_as_ubuntu_does_under_its_own_names() {
        let platforms = built_in();
        let find = |id: &str| platforms.iter().find(|p| p.id == id).unwrap();
        let (mint, ubuntu) = (find("linuxmint"), find("ubuntu"));
        assert_eq!(mint.name, "Linux Mint");
        assert_eq!(mint.detect.os_release_id, "linuxmint");
        assert_eq!(mint.checked[0].release, "22.3");
        assert_eq!(mint.checked[0].how, How::RealMachine);
        assert_eq!(mint.readers, ubuntu.readers);
    }

    #[test]
    fn ubuntu_reads_into_the_rules_in_order() {
        let ubuntu = built_in().into_iter().find(|p| p.id == "ubuntu").unwrap();
        assert_eq!(ubuntu.detect.os_release_id, "ubuntu");
        assert_eq!(ubuntu.detect.init, Init::Systemd);
        assert_eq!(ubuntu.checked[0].release, "24.04");
        assert_eq!(ubuntu.checked[0].how, How::RealMachine);
        let names: Vec<_> = ubuntu.readers.iter().map(|r| r.name).collect();
        assert_eq!(
            names,
            [
                ReaderName::LoginShell,
                ReaderName::TerminalWindow,
                ReaderName::Pam,
                ReaderName::EnvironmentD
            ]
        );

        let login = &ubuntu.readers[0];
        assert_eq!(login.format, Some(Format::Shell));
        assert!(matches!(&login.rules[0], Rule::File(f) if f.path == "/etc/profile"));
        assert!(matches!(&login.rules[1], Rule::Glob(g)
            if g.order == Order::Language
                && g.if_file_mentions.as_deref() == Some("/etc/profile.d")));
        assert_eq!(login.rules.len(), 3, "no <sets-nothing> since 2026-12-13");
        let Rule::FirstExisting(first) = &login.rules[2] else {
            panic!("{:?}", login.rules[2]);
        };
        let paths: Vec<_> = first.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["~/.bash_profile", "~/.bash_login", "~/.profile"]);

        let window = &ubuntu.readers[1];
        assert_eq!(window.format, Some(Format::Shell));
        assert!(
            matches!(&window.rules[..], [Rule::File(system), Rule::File(own)]
            if system.path == "/etc/bash.bashrc" && own.path == "~/.bashrc")
        );

        let pam = &ubuntu.readers[2];
        assert_eq!(pam.format, None);
        assert!(matches!(&pam.rules[2], Rule::File(f)
            if f.path == "/etc/default/locale" && f.via == Some(Via::Envfile)
                && f.format == Some(Format::PamEnv)));

        let env_d = &ubuntu.readers[3];
        let Rule::MergedFolders(merged) = &env_d.rules[0] else {
            panic!("{:?}", env_d.rules[0]);
        };
        assert_eq!(merged.suffix, ".conf");
        assert_eq!(merged.folders.len(), 5);
        assert!(
            matches!(&merged.folders[0], MergedFolder::ConfigHomeFolder(f)
            if f.path == "environment.d")
        );
        let Rule::RunsPrograms(programs) = &env_d.rules[1] else {
            panic!("{:?}", env_d.rules[1]);
        };
        assert_eq!(programs.entries.len(), 4);
        assert!(matches!(
            programs.entries[3],
            ProgramsEntry::ReadsTheAbove(_)
        ));
    }

    #[test]
    fn another_format_is_refused_before_its_contents_are_read() {
        // Format 2 might have elements this build doesn't know: the version is what's
        // reported, not an unknown element.
        let text = manifest("").replace("format=\"1\"", "format=\"2\"");
        let text = text.replace("</platform>", "<new-thing/></platform>");
        assert!(matches!(
            Platform::load(&text),
            Err(ManifestError::UnknownFormat { found }) if found == "2"
        ));
    }

    #[test]
    fn a_missing_format_or_root_is_refused() {
        let text = manifest("").replace(" format=\"1\"", "");
        assert!(matches!(
            Platform::load(&text),
            Err(ManifestError::NoFormat(_))
        ));
        assert!(matches!(
            Platform::load("<other format=\"1\"/>"),
            Err(ManifestError::NoFormat(_))
        ));
    }

    #[test]
    fn unknown_elements_attributes_and_values_are_refused() {
        // Each refused for its own reason, not some other mistake in the sample.
        let cases = [
            (
                r#"<reader name="pam"><script path="/x"/></reader>"#,
                "`script`",
            ),
            (
                r#"<reader name="pam"><file path="/x" format="pam-env" if="y"/></reader>"#,
                "`@if`",
            ),
            (r#"<reader name="pam" format="toml"/>"#, "`toml`"),
            (r#"<reader name="display-manager"/>"#, "`display-manager`"),
            (r#"<surprise/>"#, "`surprise`"),
        ];
        for (body, reason) in cases {
            let error = xml_error(body);
            assert!(error.contains(reason), "{body}: {error}");
        }
    }

    #[test]
    fn text_where_rules_belong_is_refused() {
        let error = xml_error(r#"<reader name="pam">some words</reader>"#);
        assert!(error.contains("`$text`"), "{error}");
    }

    #[test]
    fn a_valid_manifest_has_no_problems() {
        let text = manifest(
            r#"<reader name="login-shell" format="shell">
                 <file path="/etc/profile"/>
                 <glob path="/etc/profile.d/*.sh" order="bytes" if-file-mentions="profile.d"/>
               </reader>"#,
        );
        Platform::load(&text).unwrap();
    }

    #[test]
    fn paths_must_be_absolute_or_under_home_and_never_built() {
        for path in [
            "etc/profile",
            "~user/x",
            "/etc/../x",
            "/etc//x",
            "$HOME/x",
            "/a/./b",
        ] {
            let body =
                format!(r#"<reader name="pam"><file path="{path}" format="pam-env"/></reader>"#);
            assert_eq!(problems(&body), [Problem::BadPath(path.into())], "{path}");
        }
    }

    #[test]
    fn globs_have_one_shape() {
        for path in ["/etc/*/a.sh", "/etc/profile.d/a*.sh", "/etc/x/*.s?", "*.sh"] {
            let body = format!(
                r#"<reader name="login-shell" format="shell"><glob path="{path}" order="bytes"/></reader>"#
            );
            assert_eq!(problems(&body), [Problem::BadGlob(path.into())], "{path}");
        }
    }

    #[test]
    fn every_file_needs_a_format_and_envfile_only_on_pam_env() {
        assert_eq!(
            problems(r#"<reader name="pam"><file path="/a"/></reader>"#),
            [Problem::NoFormat("/a".into())]
        );
        assert_eq!(
            problems(
                r#"<reader name="pam"><file path="/a" format="pam-env-conf" via="envfile"/></reader>"#
            ),
            [Problem::ViaNotPamEnv("/a".into())]
        );
    }

    #[test]
    fn rules_only_where_they_mean_something() {
        assert_eq!(
            problems(
                r#"<reader name="login-shell" format="shell">
                     <glob path="/etc/p/*.sh" order="bytes" if-file-mentions="p"/></reader>"#
            ),
            [Problem::MentionsNoFile("/etc/p/*.sh".into())]
        );
        assert_eq!(
            problems(
                r#"<reader name="login-shell" format="shell">
                     <first-existing><file path="~/.a"/></first-existing></reader>"#
            ),
            [Problem::FirstExistingTooShort]
        );
        assert_eq!(
            problems(r#"<reader name="pam" format="pam-env"><sets-nothing path="/a"/></reader>"#),
            [Problem::BadSetsNothing("/a".into())]
        );
        assert_eq!(
            problems(
                r#"<reader name="login-shell" format="shell"/><reader name="login-shell" format="shell"/>"#
            ),
            [Problem::ReaderTwice(ReaderName::LoginShell)]
        );
    }

    #[test]
    fn folder_rules_are_checked() {
        assert_eq!(
            problems(
                r#"<reader name="environment-d" format="environment-d">
                     <merged-folders suffix=".conf">
                       <config-home-folder path="/abs"/>
                       <folder path="/etc/environment.d"/>
                     </merged-folders>
                     <runs-programs>
                       <folder path="/usr/lib/gen"/>
                       <reads-the-above path="/elsewhere/reader"/>
                     </runs-programs>
                   </reader>"#
            ),
            [
                Problem::BadConfigHomePath("/abs".into()),
                Problem::ReadsTheAboveOutside("/elsewhere/reader".into()),
            ]
        );
        assert_eq!(
            problems(
                r#"<reader name="environment-d" format="environment-d">
                     <runs-programs><reads-the-above path="/usr/lib/gen/x"/></runs-programs>
                   </reader>"#
            ),
            [
                Problem::EmptyRunsPrograms,
                Problem::NothingAbove,
                Problem::ReadsTheAboveOutside("/usr/lib/gen/x".into()),
            ]
        );
    }

    #[test]
    fn a_file_of_helpers_sets_nothing() {
        let text = b"\
_helper() {
    export INSIDE=1
    . /never/read
}
count=0
for i in a b; do count=1; done
unset count
";
        assert_eq!(check_sets_nothing(text), Ok(()));
    }

    #[test]
    fn what_a_sets_nothing_file_may_not_do() {
        let cases: [(&[u8], SetsSomething); 7] = [
            (b"x=1\nexport Y=2\n", SetsSomething::Exported(2)),
            (b"PATH=/bin\n", SetsSomething::LoginName(1)),
            (b"x=1\nexport x\n", SetsSomething::Export(2)),
            (b"unset EDITOR\n", SetsSomething::Unset(1)),
            (b"\n. ~/.other\n", SetsSomething::ReadsAFile(2)),
            (b"f() { . /x; }\nf\n", SetsSomething::ReadsAFile(1)),
            (b"a=1\nb=\"never closed\n", SetsSomething::NotParsedToEnd(2)),
        ];
        for (text, expected) in cases {
            assert_eq!(
                check_sets_nothing(text),
                Err(expected),
                "{}",
                String::from_utf8_lossy(text)
            );
        }
    }

    #[test]
    fn the_manifest_says_how_it_was_checked() {
        let text = manifest("").replace(
            r#"<checked release="1" how="fixtures" fixtures="fixtures/test"/>"#,
            "",
        );
        assert!(matches!(
            Platform::load(&text),
            Err(ManifestError::Invalid(p)) if p == [Problem::NothingChecked]
        ));
    }
}
