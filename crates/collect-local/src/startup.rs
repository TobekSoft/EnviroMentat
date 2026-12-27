//! Finding and reading the startup files (spec §7.1), grouped by who reads them.
//!
//! Every path is read under [`Places::root`], `/` on a real system and a fake tree in
//! tests. Paths are recorded as they are on the system (`/etc/profile`), never with the
//! root in front.

use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use enviromentat_core::RawText;
use enviromentat_core::how_to::desktop::{Desktop, Script};
use enviromentat_core::how_to::place::Sources;
use enviromentat_core::lists::OnDisk;
use enviromentat_core::model::{
    FileNote, Layer, NotSupported, Note, Origin, OsError, Owner, Rules, SkipReason, Sourced,
};
use enviromentat_core::startup::stack::{self, Shell, Source, StartupFile};
use enviromentat_core::startup::{Parsed, Statement, environment_d, pam_env, shell};

use crate::platform::{
    self, Format, MergedFolder, Order, Platform, ProgramsEntry, ReaderName, Rule, Via,
};
use crate::system::{account, found};

/// The names a login sets (login(1), ssh(1)): known to be in the environment before the
/// first startup file (spec §7.2). Every login sets them but `MAIL`, which some don't.
pub const LOGIN_NAMES: [&str; 6] = ["HOME", "LOGNAME", "MAIL", "PATH", "SHELL", "USER"];

/// How many files deep `. file` lines are followed below the startup file (spec §7.2).
const MAX_DEPTH: usize = 3;

/// Where to look.
#[derive(Debug, Clone)]
pub struct Places {
    /// The file system's root: `/`, or a fake tree in tests.
    pub root: PathBuf,
    /// The user's home folder, as a path on the system (e.g. `/home/u`).
    pub home: PathBuf,
    /// The user manager's `XDG_CONFIG_HOME`, where it reads the user's `environment.d`
    /// folder from: `~/.config` when it sets none (spec §7.1).
    pub config_home: PathBuf,
    /// When the user manager couldn't be asked, why: `config_home` is then `~/.config`,
    /// assumed.
    pub config_home_assumed: Option<String>,
    /// What each reader reads (spec §3), as detected; tests may put a made-up one here.
    pub platform: Platform,
    /// Whose rules those are, and how they were checked for this release.
    pub rules: Rules,
}

/// The built-in manifest that matches the system under `root` (spec §12).
fn detected(root: &Path, home: &Path) -> Result<(Platform, Rules), NotSupported> {
    platform::detect(&found(root, home), platform::built_in())
}

impl Places {
    /// This machine, for a user with this home folder, if a built-in manifest matches it.
    /// Asks systemd's user manager for its `XDG_CONFIG_HOME` (spec §7.1, §12).
    pub fn this_machine(home: PathBuf) -> Result<Self, NotSupported> {
        let root = PathBuf::from("/");
        let (platform, rules) = detected(&root, &home)?;
        let (config_home, config_home_assumed) = ask_config_home(&home);
        Ok(Places {
            root,
            home,
            config_home,
            config_home_assumed,
            platform,
            rules,
        })
    }

    /// A made-up system under `root` (fixtures, the hidden `--root` option), detected as
    /// this machine is, with systemd's default `~/.config`. Never asks this machine's user
    /// manager, which knows nothing of the fake tree.
    pub fn fake(root: PathBuf, home: PathBuf) -> Result<Self, NotSupported> {
        let (platform, rules) = detected(&root, &home)?;
        Ok(Self::fake_with(root, home, platform, rules))
    }

    /// A made-up tree read with `platform`'s rules, without detection: for tests whose tree
    /// holds only the files they are about. The rules are labelled by the tree's release.
    pub fn with_platform(root: PathBuf, home: PathBuf, platform: Platform) -> Self {
        let release = found(&root, &home).release;
        let rules = platform::rules(&platform, release.as_deref());
        Self::fake_with(root, home, platform, rules)
    }

    fn fake_with(root: PathBuf, home: PathBuf, platform: Platform, rules: Rules) -> Self {
        Places {
            root,
            config_home: home.join(".config"),
            home,
            config_home_assumed: None,
            platform,
            rules,
        }
    }

    /// Where a path on the system really is.
    pub fn real(&self, path: &Path) -> PathBuf {
        self.root.join(path.strip_prefix("/").unwrap_or(path))
    }

    /// What is at a list entry's path (spec §10's ✓/✗): `entry` is a path on the system,
    /// absolute (the caller leaves out empty, relative and unknown entries). A link is
    /// followed inside the root, as the startup files' links are. Only looks: never reads.
    pub fn on_disk(&self, entry: &RawText) -> OnDisk {
        let path = resolve(self, Path::new(OsStr::from_bytes(entry.as_bytes())));
        match std::fs::metadata(&path) {
            Ok(metadata) if metadata.is_dir() => OnDisk::Folder,
            Ok(_) => OnDisk::NotAFolder,
            // `NotADirectory`: a part on the way is a file, so nothing is there.
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                OnDisk::Missing
            }
            Err(error) => OnDisk::CouldNotLook(OsError::from(&error)),
        }
    }

    /// Whose the startup file at `path` is (spec §10, By place). A link is judged by the
    /// file it leads to.
    pub fn owner(&self, path: &RawText) -> Owner {
        let path = tidy(&target(self, Path::new(OsStr::from_bytes(path.as_bytes()))));
        if path.starts_with(&self.home) {
            Owner::Yours
        } else if path.parent() == Some(Path::new("/etc")) || self.names(&path) {
            Owner::System
        } else {
            Owner::App
        }
    }

    /// Whether the manifest names the file at `path` itself, not only a folder it's in.
    fn names(&self, path: &Path) -> bool {
        let is_it = |file: &platform::File| self.system_path(&file.path) == path;
        self.platform
            .readers
            .iter()
            .flat_map(|reader| &reader.rules)
            .any(|rule| match rule {
                Rule::File(file) => is_it(file),
                Rule::FirstExisting(first) => first.files.iter().any(is_it),
                _ => false,
            })
    }

    /// A manifest's path on the system: `~/` is the user's home folder.
    fn system_path(&self, written: &str) -> PathBuf {
        match written.strip_prefix("~/") {
            Some(relative) => self.home.join(relative),
            None => PathBuf::from(written),
        }
    }
}

/// What is in the environment before the first startup file: the names a login sets
/// (login(1) and ssh(1) document them), with the values the account gives (`HOME`, and
/// `LOGNAME`, `SHELL` and `USER` from `/etc/passwd`). `PATH` and `MAIL` have none: only the
/// login knows them. Knowing the names matters even so: `PATH="$HOME/bin:$PATH"`, with no
/// `export`, still changes the environment, since `PATH` is in it already.
pub fn inherited(places: &Places) -> Vec<(RawText, Option<RawText>)> {
    let account = account(&places.root, &places.home);
    LOGIN_NAMES
        .into_iter()
        .map(|name| {
            let value = match name {
                "HOME" => Some(RawText::from(places.home.as_os_str().as_bytes())),
                // `as_ref` borrows the account, so each name can look at it.
                "LOGNAME" | "USER" => account.as_ref().map(|a| RawText::from(a.name.as_str())),
                "SHELL" => account.as_ref().map(|a| RawText::from(a.shell.as_str())),
                _ => None,
            };
            (RawText::from(name), value)
        })
        .collect()
}

/// The part of [`inherited`] that every login sets, so each has a row of its own (spec
/// §10). Not `MAIL`: some logins don't set it, and nothing here can tell.
pub fn set_by_every_login(places: &Places) -> Vec<(RawText, Option<RawText>)> {
    let mut names = inherited(places);
    names.retain(|(name, _)| name.as_bytes() != b"MAIL");
    names
}

/// The line that gives `PATH` its first value at login, as a layer: the last one in
/// `/etc/environment` (spec §10, The whole of `PATH`). `None` when that isn't sure to be the
/// one: no such line, or another file the login may read sets `PATH` too, or can't be read.
pub fn login_path(places: &Places) -> Option<Layer> {
    let group = pam(places);
    // `pam_env.conf`'s format isn't worked out: a line there about `PATH` is enough to stop.
    let may_change_it = |file: &StartupFile| {
        file.parsed.notes.iter().any(|note| match note {
            FileNote::NotReadable { .. } => true,
            FileNote::PamEnvConfSettings => {
                let path = Path::new(OsStr::from_bytes(file.path.as_bytes()));
                // Gone or unreadable since it was read above: not sure, so stop too.
                std::fs::read(resolve(places, path))
                    .map_or(true, |text| pam_env::mentions(&text, b"PATH"))
            }
            _ => false,
        })
    };
    if group.files.iter().any(may_change_it) {
        return None;
    }
    let vars = stack::assemble(&group.files, &[], Shell::Interactive);
    let path = vars
        .into_iter()
        .find(|var| var.name.as_bytes() == b"PATH")?;
    let from_environment = |layer: &Layer| {
        layer
            .location
            .as_ref()
            .is_some_and(|at| at.file.as_bytes() == b"/etc/environment")
    };
    if !path.layers.iter().all(from_environment) {
        return None;
    }
    // `into_iter` takes the layers out of `path`, which isn't needed any more.
    path.layers.into_iter().next_back()
}

/// Some startup files, in the order their reader reads them, with notes about the group
/// as a whole.
#[derive(Debug, Clone, Default)]
pub struct Group {
    pub files: Vec<StartupFile>,
    pub notes: Vec<Note>,
}

/// What bash reads as a login shell (`bash -l`), by the platform's rules: on Ubuntu
/// `/etc/profile`, the `/etc/profile.d/*.sh` it reads (if it does), then the first of
/// `~/.bash_profile`, `~/.bash_login`, `~/.profile`, the others listed as skipped: the
/// known trap of spec §7.1.
pub fn login_shell(places: &Places) -> Group {
    read_reader(places, ReaderName::LoginShell)
}

/// What bash reads in a new terminal window, which isn't a login shell, by the platform's
/// rules: on Ubuntu `/etc/bash.bashrc`, then `~/.bashrc` (spec §12).
pub fn terminal_window(places: &Places) -> Group {
    read_reader(places, ReaderName::TerminalWindow)
}

/// The scripts a desktop login runs after `~/.profile` (spec §12). Kept
/// here, not in the manifests, until M6 reads them as a reader of its own (spec §10).
const DESKTOP_SCRIPTS: &str = "/etc/X11/Xsession.d";

/// What the desktop login runs after `~/.profile`. `None` without the scripts' folder: no
/// desktop.
fn desktop(places: &Places) -> Option<Desktop> {
    let folder = Path::new(DESKTOP_SCRIPTS);
    if !resolve(places, folder).is_dir() {
        return None;
    }
    // The names the login runs: letters, digits, `_` and `-` (lightdm-session), so not a
    // package manager's leftovers (`90qt-a11y.dpkg-old`).
    let runs = |path: &PathBuf| {
        path.file_name().is_some_and(|name| {
            name.as_bytes()
                .iter()
                .all(|&b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
    };
    let (paths, _) = list(places, folder, "");
    let scripts = paths
        .into_iter()
        .filter(runs)
        .map(|path| Script {
            path: raw_path(&path),
            text: std::fs::read(resolve(places, &path)).ok(),
        })
        .collect();
    let others = [
        PathBuf::from("/etc/xprofile"),
        places.home.join(".xprofile"),
        places.home.join(".xsessionrc"),
    ];
    Some(Desktop {
        scripts,
        others: others
            .iter()
            .filter(|path| resolve(places, path).exists())
            .map(|path| raw_path(path))
            .collect(),
    })
}

/// Whether `file` has a `. file` line for `path`, there or not, or reads a file that does.
fn reads(file: &StartupFile, path: &RawText) -> bool {
    file.sources.iter().any(|source| {
        source.path == *path || source.file.as_ref().is_some_and(|read| reads(read, path))
    })
}

/// The files that matter to changing a setting (spec §10, `how-to`).
pub fn how_to_sources(places: &Places) -> Sources {
    let in_home = |name: &str| raw_path(&places.home.join(name));
    let profile = in_home(".profile");
    let mut login = login_shell(places).files;
    // The desktop login reads `~/.profile` whatever bash would read, and never
    // `~/.bash_profile` or `~/.bash_login` (spec §12).
    let bash_only = [in_home(".bash_profile"), in_home(".bash_login")];
    // The first of them, if there, is what bash reads in place of `~/.profile`.
    let instead = login
        .iter()
        .find(|file| {
            bash_only.contains(&file.path) && file.skipped.is_none() && !reads(file, &profile)
        })
        .cloned();
    login.retain(|file| !bash_only.contains(&file.path));
    for file in &mut login {
        if file.path == profile {
            file.skipped = None;
        }
    }
    Sources {
        profile,
        bashrc: in_home(".bashrc"),
        login,
        instead,
        terminal: terminal_window(places).files,
        pam: pam(places).files,
        environment_d: environment_d(places).files,
        desktop: desktop(places),
        // `MAIL` too: some logins set it, so "nothing sets it" can't be said.
        start: inherited(places),
    }
}

/// What PAM's `pam_env` may read at login, by the platform's rules: on Ubuntu
/// `pam_env.conf`, `/etc/environment`, `/etc/default/locale`, `~/.pam_environment`. Which
/// of these a given login really reads is set per service in `/etc/pam.d` (spec §12):
/// worked out with the desktop context (M6). Until then this lists every one that exists.
pub fn pam(places: &Places) -> Group {
    read_reader(places, ReaderName::Pam)
}

/// What systemd's user manager reads, by the platform's rules: every `*.conf` in the
/// `environment.d` folders, sorted by file name whatever the folder, and a note for each
/// program that adds settings no file shows.
pub fn environment_d(places: &Places) -> Group {
    read_reader(places, ReaderName::EnvironmentD)
}

/// The shell rules that apply to every file a reader follows (spec §7.2).
#[derive(Default)]
struct ShellRules {
    /// Files known to set nothing: not followed when sourced (`<sets-nothing>`).
    sets_nothing: Vec<Vec<u8>>,
    /// Folders whose files the reader lists itself, after the file whose loop reads them
    /// (`/etc/profile.d`): that loop's `. $i` line gets no entry (spec §7.1).
    listed_folders: Vec<Vec<u8>>,
}

/// Reads what one reader reads, following its rules in order. A platform without that
/// reader reads nothing.
fn read_reader(places: &Places, name: ReaderName) -> Group {
    let mut group = Group::default();
    let Some(reader) = places.platform.readers.iter().find(|r| r.name == name) else {
        return group;
    };
    let mut shell_rules = ShellRules::default();
    for rule in &reader.rules {
        match rule {
            Rule::SetsNothing(sets) => shell_rules.sets_nothing.push(sets.path.as_bytes().to_vec()),
            Rule::Glob(glob) => {
                if let Some((folder, _)) = glob.path.rsplit_once('/') {
                    shell_rules.listed_folders.push(folder.as_bytes().to_vec());
                }
            }
            _ => {}
        }
    }
    let read_one = |path: &Path, format: Format, via: Option<Via>| {
        let origin = origin(name, format, via);
        match format {
            Format::Shell => read_shell(places, path, origin, &shell_rules),
            _ => read(places, path, origin, format),
        }
    };

    // The file the previous rule read, for `if-file-mentions`.
    let mut previous: Option<PathBuf> = None;
    for rule in &reader.rules {
        let mut read_here = None;
        match rule {
            Rule::File(file) => {
                let path = places.system_path(&file.path);
                // `validate` made sure every file has a format.
                let format = file.format.or(reader.format).unwrap_or(Format::Shell);
                if let Some(found) = read_one(&path, format, file.via) {
                    group.files.push(found);
                    read_here = Some(path);
                }
            }
            Rule::Glob(glob) => {
                // Read only if the file before mentions it (detect, don't assume).
                let mentioned = match &glob.if_file_mentions {
                    None => true,
                    Some(text) => previous.as_ref().is_some_and(|before| {
                        std::fs::read(resolve(places, before))
                            .is_ok_and(|bytes| contains(&bytes, text.as_bytes()))
                    }),
                };
                let Some((folder, pattern)) = glob.path.rsplit_once('/') else {
                    continue;
                };
                if mentioned {
                    let suffix = pattern.trim_start_matches('*');
                    let (paths, notes) = list(places, &places.system_path(folder), suffix);
                    group.notes.extend(notes);
                    let format = reader.format.unwrap_or(Format::Shell);
                    for path in paths {
                        if let Some(mut found) = read_one(&path, format, None) {
                            // bash sorts these by the language setting, the app by bytes
                            // (§7.1).
                            found.by_language = glob.order == Order::Language;
                            group.files.push(found);
                        }
                    }
                }
            }
            Rule::FirstExisting(first) => {
                // As the user writes them, `~/...`: the same on every machine.
                let among: Vec<RawText> = first
                    .files
                    .iter()
                    .map(|f| RawText::from(f.path.as_str()))
                    .collect();
                let mut read_instead: Option<&str> = None;
                for file in &first.files {
                    let path = places.system_path(&file.path);
                    let format = file.format.or(reader.format).unwrap_or(Format::Shell);
                    let Some(mut found) = read_one(&path, format, file.via) else {
                        continue;
                    };
                    match read_instead {
                        None => read_instead = Some(&file.path),
                        Some(first) => {
                            found.skipped = Some(SkipReason::NotFirstExisting {
                                read_instead: RawText::from(first),
                                among: among.clone(),
                            });
                        }
                    }
                    group.files.push(found);
                }
            }
            Rule::MergedFolders(merged) => {
                read_merged(places, merged, reader.format, &mut group);
            }
            Rule::RunsPrograms(programs) => group.notes.extend(program_notes(places, programs)),
            Rule::SetsNothing(_) => {}
        }
        previous = read_here;
    }
    group
}

/// Which kind of source a file is, from who reads it and how (spec §5).
fn origin(reader: ReaderName, format: Format, via: Option<Via>) -> Origin {
    match (reader, format, via) {
        (ReaderName::TerminalWindow, Format::Shell, _) => Origin::Bashrc,
        (_, Format::Shell, _) => Origin::Profile,
        (_, Format::EnvironmentD, _) => Origin::EnvironmentD,
        (_, Format::PamEnvConf, _) => Origin::PamEnvConf,
        (_, Format::PamEnv, Some(Via::Envfile)) => Origin::PamEnvFile,
        (ReaderName::EnvironmentD, Format::PamEnv, None) => Origin::EnvironmentD,
        (_, Format::PamEnv, None) => Origin::SystemEnvironmentFile,
    }
}

/// Reads a shell startup file and, in turn, the files it reads with `. file` (spec
/// §7.2). `None` if it doesn't exist.
fn read_shell(
    places: &Places,
    path: &Path,
    origin: Origin,
    rules: &ShellRules,
) -> Option<StartupFile> {
    let mut file = read(places, path, origin, Format::Shell)?;
    let mut chain = vec![file.path.clone()];
    follow(places, &mut file, &mut chain, rules);
    Some(file)
}
/// Fills in `file.sources`: for each `. file` line, what became of it, with the file read
/// when it is followed (and its own `. file` lines, recursively). `chain` holds the files
/// being read, from the startup file down to `file`: one already there would read itself.
fn follow(places: &Places, file: &mut StartupFile, chain: &mut Vec<RawText>, rules: &ShellRules) {
    let home = places.home.as_os_str().as_bytes();
    let mut sources = Vec::new();
    for statement in &file.parsed.statements {
        let Statement::Source {
            written,
            from_loop,
            line,
            ..
        } = statement
        else {
            continue;
        };
        // `/etc/profile`'s loop over `/etc/profile.d/*.sh`: those files are listed on
        // their own, right after it (spec §7.1), so no entry and no note.
        let listed = rules.listed_folders.iter().any(|folder| {
            written
                .strip_prefix(folder.as_slice())
                .is_some_and(|rest| rest.starts_with(b"/"))
        });
        if *from_loop && listed {
            continue;
        }
        let found = if *from_loop {
            None
        } else {
            // What `/dev/stdin` or `/proc/self/fd/3` leads to depends on the program that
            // opens it: for this one, its own keyboard or pipe.
            shell::source_path(written, home).filter(|path| {
                let of_the_program = path.starts_with(b"/dev/") || path.starts_with(b"/proc/");
                !of_the_program || path == b"/dev/null"
            })
        };
        let (path, outcome, sourced) = match found {
            None => (
                RawText::from(written.as_slice()),
                Sourced::PathNotKnown,
                None,
            ),
            Some(found) => {
                let path = RawText::from(found.as_slice());
                let outcome_and_file = if rules.sets_nothing.contains(&found) {
                    (Sourced::SetsNothing, None)
                } else if chain.contains(&path) {
                    (Sourced::Loop, None)
                } else if chain.len() > MAX_DEPTH {
                    (Sourced::TooDeep, None)
                } else {
                    let found_path = Path::new(OsStr::from_bytes(&found));
                    let origin = if found.ends_with(b"bashrc") {
                        Origin::Bashrc
                    } else {
                        file.origin
                    };
                    match read(places, found_path, origin, Format::Shell) {
                        None => (Sourced::NotThere, None),
                        Some(mut sourced) => {
                            chain.push(path.clone());
                            follow(places, &mut sourced, chain, rules);
                            chain.pop();
                            (Sourced::Followed, Some(sourced))
                        }
                    }
                };
                (path, outcome_and_file.0, outcome_and_file.1)
            }
        };
        sources.push(Source {
            line: *line,
            written: written.clone(),
            path,
            outcome,
            file: sourced,
        });
    }
    file.sources = sources;
}

/// Asks systemd's user manager for its `XDG_CONFIG_HOME` (`systemctl --user
/// show-environment`), keeping that one value: the rest of its environment is dropped
/// unread, never printed. When it can't be asked: `~/.config`, and why.
fn ask_config_home(home: &Path) -> (PathBuf, Option<String>) {
    let output = Command::new("systemctl")
        .args(["--user", "show-environment"])
        .output();
    match output {
        Ok(output) if output.status.success() => (config_home_from(&output.stdout, home), None),
        Ok(output) => {
            let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let why = if error.is_empty() {
                output.status.to_string()
            } else {
                error
            };
            (home.join(".config"), Some(why))
        }
        Err(error) => (home.join(".config"), Some(error.to_string())),
    }
}

/// `XDG_CONFIG_HOME` from `show-environment`'s `NAME=value` lines, when it is an
/// absolute path; otherwise `~/.config`, systemd's own rule.
fn config_home_from(output: &[u8], home: &Path) -> PathBuf {
    output
        .split(|&byte| byte == b'\n')
        .find_map(|line| line.strip_prefix(b"XDG_CONFIG_HOME="))
        .map(|value| PathBuf::from(OsStr::from_bytes(value)))
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".config"))
}

/// `<merged-folders>` (systemd's `environment.d`): every file ending in the suffix in the
/// folders, sorted by file name whatever the folder. Of files with the same name, the one
/// in the folder with the highest precedence is read and the others are skipped; a link to
/// `/dev/null` turns a file off.
fn read_merged(
    places: &Places,
    merged: &platform::MergedFolders,
    format: Option<Format>,
    group: &mut Group,
) {
    // `validate` made sure the reader has a format.
    let format = format.unwrap_or(Format::EnvironmentD);
    let folders: Vec<PathBuf> = merged
        .folders
        .iter()
        .map(|folder| match folder {
            MergedFolder::Folder(f) => places.system_path(&f.path),
            MergedFolder::ConfigHomeFolder(f) => places.config_home.join(&f.path),
        })
        .collect();
    // (file name, precedence: 0 is highest, path)
    let mut found: Vec<(Vec<u8>, usize, PathBuf)> = Vec::new();
    for (precedence, folder) in folders.iter().enumerate() {
        let (paths, notes) = list(places, folder, &merged.suffix);
        group.notes.extend(notes);
        for path in paths {
            let name = path.file_name().map(OsStr::as_bytes).unwrap_or_default();
            found.push((name.to_vec(), precedence, path));
        }
    }
    // By name; among the same name, lowest precedence first so the one read comes last.
    found.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));

    for (index, (name, _, path)) in found.iter().enumerate() {
        // The one read is the last with this name: `rfind` searches from the end.
        let winner = found[index + 1..]
            .iter()
            .rfind(|(other, _, _)| other == name);
        let turned_off = link_target(places, path).is_some_and(|t| t == Path::new("/dev/null"));
        let skipped = match winner {
            Some((_, _, winner)) => Some(SkipReason::ReplacedBy {
                winner: raw_path(winner),
            }),
            None if turned_off => Some(SkipReason::TurnedOff),
            None => None,
        };
        if turned_off {
            // Nothing to read in /dev/null: shown only to say it is off.
            let mut file =
                StartupFile::new(Origin::EnvironmentD, raw_path(path), Parsed::default());
            file.skipped = skipped;
            group.files.push(file);
            continue;
        }
        if let Some(mut file) = read(places, path, Origin::EnvironmentD, format) {
            file.skipped = skipped;
            group.files.push(file);
        }
    }

    let uses_config_home = merged
        .folders
        .iter()
        .any(|folder| matches!(folder, MergedFolder::ConfigHomeFolder(_)));
    if let Some(message) = &places.config_home_assumed
        && uses_config_home
    {
        group.notes.push(Note::ConfigHomeAssumed {
            assumed: raw_path(&places.config_home),
            message: message.clone(),
        });
    }
}

/// `<runs-programs>`: programs that add settings ("environment generators", for
/// systemd). What they add can't be read from a file, so each gets a note, except the one
/// named as reading the folders above (systemd's own), whose settings are shown already.
fn program_notes(places: &Places, programs: &platform::RunsPrograms) -> Vec<Note> {
    let reads_the_above: Vec<PathBuf> = programs
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ProgramsEntry::ReadsTheAbove(f) => Some(places.system_path(&f.path)),
            ProgramsEntry::Folder(_) => None,
        })
        .collect();
    let mut notes = Vec::new();
    for entry in &programs.entries {
        let ProgramsEntry::Folder(folder) = entry else {
            continue;
        };
        let (paths, _) = list(places, &places.system_path(&folder.path), "");
        for path in paths {
            if reads_the_above.contains(&path) {
                continue;
            }
            notes.push(Note::RunsPrograms {
                program: raw_path(&path),
            });
        }
    }
    notes
}

/// The file's text. Only a real file's: reading a pipe or a terminal could wait for ever.
fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    let kind = std::fs::metadata(path)?.file_type();
    if kind.is_file() || kind.is_dir() || path == Path::new("/dev/null") {
        // A folder gives the system's own error.
        std::fs::read(path)
    } else {
        Err(io::Error::other("it isn't a regular file"))
    }
}

/// Reads and parses one file. `None` if it doesn't exist; a file that can't be read is
/// returned with a note and nothing in it.
fn read(places: &Places, path: &Path, origin: Origin, format: Format) -> Option<StartupFile> {
    let parsed = match read_file(&resolve(places, path)) {
        Ok(text) => match format {
            Format::Shell => shell::parse(&text),
            Format::PamEnv => pam_env::parse(&text),
            Format::EnvironmentD => environment_d::parse(&text),
            Format::PamEnvConf => {
                let mut parsed = Parsed::default();
                if pam_env::has_settings(&text) {
                    parsed.notes.push(FileNote::PamEnvConfSettings);
                }
                parsed
            }
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => Parsed {
            statements: Vec::new(),
            notes: vec![FileNote::NotReadable {
                error: OsError::from(&error),
            }],
            ..Parsed::default()
        },
    };
    Some(StartupFile::new(origin, raw_path(path), parsed))
}

/// The files in `folder` whose names end with `suffix`, sorted by name. A missing
/// folder has none; one that can't be read gives a note.
fn list(places: &Places, folder: &Path, suffix: &str) -> (Vec<PathBuf>, Vec<Note>) {
    let entries = match std::fs::read_dir(resolve(places, folder)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return (Vec::new(), Vec::new()),
        Err(error) => {
            let note = Note::FolderNotReadable {
                folder: raw_path(folder),
                error: OsError::from(&error),
            };
            return (Vec::new(), vec![note]);
        }
    };
    let mut names: Vec<_> = entries
        .flatten()
        .map(|entry| entry.file_name())
        .filter(|name| name.as_bytes().ends_with(suffix.as_bytes()))
        .collect();
    // Byte order. bash sorts `*.sh` by the locale's rules, which can differ for
    // unusual names; systemd sorts by bytes.
    names.sort();
    let paths = names.into_iter().map(|name| folder.join(name)).collect();
    (paths, Vec::new())
}

/// Where a link at `path` points, as a path on the system. `None` if it isn't a link.
fn link_target(places: &Places, path: &Path) -> Option<PathBuf> {
    std::fs::read_link(places.real(path)).ok().map(|target| {
        if target.is_absolute() {
            target
        } else {
            path.parent().unwrap_or(Path::new("/")).join(target)
        }
    })
}

/// Where `path` really is, following links inside the root: an absolute link target
/// means a path on the system, not on the machine running the tests.
fn resolve(places: &Places, path: &Path) -> PathBuf {
    places.real(&target(places, path))
}

/// The path on the system that `path` leads to, through any links.
fn target(places: &Places, path: &Path) -> PathBuf {
    let mut path = path.to_path_buf();
    // A limit, in case links point at each other.
    for _ in 0..16 {
        match link_target(places, &path) {
            Some(target) => path = target,
            None => break,
        }
    }
    path
}

/// `path` with each `..` worked out: `/etc/default/../locale.conf` is `/etc/locale.conf`.
fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// Whether `needle` appears anywhere in `haystack`.
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn raw_path(path: &Path) -> RawText {
    RawText::from(path.as_os_str().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::FakeTree;
    use enviromentat_core::how_to::Action;
    use enviromentat_core::how_to::after::after;
    use enviromentat_core::how_to::place::{Place, place};
    use enviromentat_core::model::{Location, OsErrorKind};
    use enviromentat_core::startup::stack::{self, Shell};

    /// `. /dev/stdin <<< "$(tool completion)"`: reading it here would wait for the keyboard.
    #[test]
    fn what_isnt_a_file_is_never_read() {
        let tree = FakeTree::new("not-a-file");
        tree.write("/home/u/.profile", b". /dev/stdin\n. ~/pipe\nexport A=1\n");
        let pipe = tree.path("/home/u/pipe");
        assert!(
            Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .unwrap()
                .success()
        );
        // A regular file in its place, as when the app's own input is one.
        tree.write("/dev/stdin", b"export NOT_FROM_HERE=1\n");
        let rules = ShellRules {
            sets_nothing: Vec::new(),
            listed_folders: Vec::new(),
        };
        let path = Path::new("/home/u/.profile");
        let profile = read_shell(&places(&tree), path, Origin::Profile, &rules).unwrap();
        assert_eq!(profile.sources[0].outcome, Sourced::PathNotKnown);
        let pipe = profile.sources[1].file.as_ref().unwrap();
        assert!(matches!(
            pipe.parsed.notes.as_slice(),
            [FileNote::NotReadable { .. }]
        ));
    }

    #[test]
    fn a_list_entry_is_a_folder_a_file_missing_or_not_looked_at() {
        let tree = FakeTree::new("on-disk");
        tree.write("/opt/tool/bin/tool", b"");
        tree.write("/opt/file", b"");
        // An absolute link means the fake system's path, not this machine's.
        tree.symlink("/opt/linked", "/opt/tool/bin");
        tree.write("/locked/bin/x", b"");
        let places = places(&tree);
        let on_disk = |entry: &str| places.on_disk(&RawText::from(entry));
        assert_eq!(on_disk("/opt/tool/bin"), OnDisk::Folder);
        assert_eq!(on_disk("/opt/linked"), OnDisk::Folder);
        assert_eq!(on_disk("/opt/file"), OnDisk::NotAFolder);
        assert_eq!(on_disk("/opt/none"), OnDisk::Missing);
        assert_eq!(on_disk("/opt/file/bin"), OnDisk::Missing);
        tree.lock("/locked");
        if std::fs::read_dir(tree.path("/locked")).is_ok() {
            eprintln!("skipped the locked folder: permissions are not enforced for this user");
            return;
        }
        let OnDisk::CouldNotLook(error) = on_disk("/locked/bin") else {
            panic!("{:?}", on_disk("/locked/bin"));
        };
        assert_eq!(error.kind, OsErrorKind::PermissionDenied);
    }

    fn places(tree: &FakeTree) -> Places {
        let ubuntu = platform::built_in().into_iter().find(|p| p.id == "ubuntu");
        Places::with_platform(tree.root.clone(), PathBuf::from("/home/u"), ubuntu.unwrap())
    }

    /// A made-up system of the three files detection reads (spec §13).
    fn system(name: &str, os_release: &str, init: &str, shell: &str) -> FakeTree {
        let tree = FakeTree::new(name);
        tree.write("/etc/os-release", os_release.as_bytes());
        tree.write("/proc/1/comm", format!("{init}\n").as_bytes());
        let passwd = format!("root:x:0:0:root:/root:/bin/bash\nu:x:1000:1000::/home/u:{shell}\n");
        tree.write("/etc/passwd", passwd.as_bytes());
        tree
    }

    fn detect_tree(tree: &FakeTree) -> Result<Places, NotSupported> {
        Places::fake(tree.root.clone(), PathBuf::from("/home/u"))
    }

    #[test]
    fn a_made_up_ubuntu_is_detected_and_a_later_release_labelled() {
        let tree = system(
            "detect-ubuntu",
            "ID=ubuntu\nVERSION_ID=\"26.04\"\n",
            "systemd",
            "/bin/bash",
        );
        let places = detect_tree(&tree).unwrap();
        assert_eq!(places.platform.id, "ubuntu");
        assert_eq!(places.rules.release.as_deref(), Some("26.04"));
        assert_eq!(
            places.rules.checked,
            enviromentat_core::model::Checked::NotChecked
        );
    }

    /// Spec §12, §13: other distros, no systemd, another login shell, nothing at all.
    #[test]
    fn other_setups_are_not_supported() {
        let cases = [
            (
                "detect-pop",
                "ID=pop\nID_LIKE=\"ubuntu debian\"\n",
                "systemd",
                "/bin/bash",
            ),
            ("detect-fedora", "ID=fedora\n", "systemd", "/bin/bash"),
            ("detect-runit", "ID=ubuntu\n", "runit", "/bin/bash"),
            ("detect-zsh", "ID=linuxmint\n", "systemd", "/bin/zsh"),
        ];
        for (name, os_release, init, shell) in cases {
            let tree = system(name, os_release, init, shell);
            assert!(detect_tree(&tree).is_err(), "{name}");
        }
        let empty = FakeTree::new("detect-empty");
        let refused = detect_tree(&empty).unwrap_err();
        assert_eq!(*refused.found, enviromentat_core::model::Found::default());
    }

    /// Each file as "path" or "path [why, in short]".
    fn listing(group: &Group) -> Vec<String> {
        group
            .files
            .iter()
            .map(|file| {
                let path = file.path.to_string_lossy();
                match &file.skipped {
                    None => path.into_owned(),
                    Some(SkipReason::NotFirstExisting {
                        read_instead,
                        among,
                    }) => {
                        let among: Vec<_> = among.iter().map(|a| a.to_string_lossy()).collect();
                        format!(
                            "{path} [first of {}: {}]",
                            among.join(" "),
                            read_instead.to_string_lossy()
                        )
                    }
                    Some(SkipReason::ReplacedBy { winner }) => {
                        format!("{path} [replaced by {}]", winner.to_string_lossy())
                    }
                    Some(SkipReason::TurnedOff) => format!("{path} [turned off]"),
                    Some(SkipReason::NotInteractive { .. }) => format!("{path} [not interactive]"),
                    // Only lines are skipped this way, never a whole file.
                    Some(
                        SkipReason::NoFolder { .. }
                        | SkipReason::FolderThere { .. }
                        | SkipReason::InListAlready { .. },
                    ) => {
                        format!("{path} [decided check]")
                    }
                }
            })
            .collect()
    }

    #[test]
    fn login_shell_order_and_the_bash_profile_trap() {
        let tree = FakeTree::new("startup-login");
        tree.write(
            "/etc/profile",
            b"for i in /etc/profile.d/*.sh; do . $i; done\n",
        );
        tree.write("/etc/profile.d/b.sh", b"export B=1\n");
        tree.write("/etc/profile.d/a.sh", b"export A=1\n");
        tree.write("/etc/profile.d/not-a-script.txt", b"");
        tree.write("/home/u/.profile", b"export EDITOR=nano\n");
        tree.write("/home/u/.bash_profile", b"export EDITOR=vim\n");
        let group = login_shell(&places(&tree));
        assert_eq!(
            listing(&group),
            [
                "/etc/profile",
                "/etc/profile.d/a.sh",
                "/etc/profile.d/b.sh",
                "/home/u/.bash_profile",
                "/home/u/.profile [first of ~/.bash_profile ~/.bash_login ~/.profile: \
                 ~/.bash_profile]",
            ]
        );
        // The loop reads the profile.d files listed above: no note says it again.
        assert_eq!(group.files[0].notes(), []);
        // Only the profile.d files are sorted by bash by the language setting.
        let by_language: Vec<bool> = group.files.iter().map(|file| file.by_language).collect();
        assert_eq!(by_language, [false, true, true, false, false]);
    }

    /// Each `. file` line of `file`, and those of the files it read, as
    /// "line: path [outcome]", indented by depth.
    fn sourced(file: &StartupFile) -> Vec<String> {
        let mut out = Vec::new();
        fn walk(file: &StartupFile, depth: usize, out: &mut Vec<String>) {
            for source in &file.sources {
                out.push(format!(
                    "{}{}: {} [{:?}]",
                    "  ".repeat(depth),
                    source.line,
                    source.path.to_string_lossy(),
                    source.outcome
                ));
                if let Some(sourced) = &source.file {
                    walk(sourced, depth + 1, out);
                }
            }
        }
        walk(file, 0, &mut out);
        out
    }

    #[test]
    fn sourced_files_are_followed_by_their_known_paths() {
        let tree = FakeTree::new("startup-follow");
        tree.write(
            "/home/u/.profile",
            b"if [ -f \"$HOME/.bashrc\" ]; then\n  . \"$HOME/.bashrc\"\nfi\n",
        );
        tree.write(
            "/home/u/.bashrc",
            b"case $- in *i*) ;; *) return;; esac\n\
              [ -f ~/.bash_aliases ] && . ~/.bash_aliases\n\
              . /usr/share/bash-completion/bash_completion\n\
              . \"$HOME/.cargo/env\"\n\
              export NVM_DIR=\"$HOME/.nvm\"\n\
              [ -s \"$NVM_DIR/nvm.sh\" ] && . \"$NVM_DIR/nvm.sh\"\n",
        );
        tree.write(
            "/home/u/.cargo/env",
            b"export PATH=\"$HOME/.cargo/bin:$PATH\"\n",
        );
        let group = login_shell(&places(&tree));
        assert_eq!(listing(&group), ["/home/u/.profile"]);
        assert_eq!(
            sourced(&group.files[0]),
            [
                "2: /home/u/.bashrc [Followed]",
                "  2: /home/u/.bash_aliases [NotThere]",
                "  3: /usr/share/bash-completion/bash_completion [NotThere]",
                "  4: /home/u/.cargo/env [Followed]",
                "  6: \"$NVM_DIR/nvm.sh\" [PathNotKnown]",
            ]
        );
        let bashrc = group.files[0].sources[0].file.as_ref().unwrap();
        assert_eq!(bashrc.origin, Origin::Bashrc);
        assert_eq!(bashrc.path, RawText::from("/home/u/.bashrc"));
    }

    #[test]
    fn loops_and_deep_chains_stop() {
        let tree = FakeTree::new("startup-follow-limits");
        // ~/.profile -> a -> b -> c -> d: d is four files below ~/.profile.
        tree.write("/home/u/.profile", b". ~/a\n");
        tree.write("/home/u/a", b". ~/b\n. ~/.profile\n");
        tree.write("/home/u/b", b". ~/c\n");
        tree.write("/home/u/c", b". ~/d\n");
        tree.write("/home/u/d", b"export D=1\n");
        let group = login_shell(&places(&tree));
        assert_eq!(
            sourced(&group.files[0]),
            [
                "1: /home/u/a [Followed]",
                "  1: /home/u/b [Followed]",
                "    1: /home/u/c [Followed]",
                "      1: /home/u/d [TooDeep]",
                "  2: /home/u/.profile [Loop]",
            ]
        );
    }

    #[test]
    fn the_same_file_twice_in_a_row_is_read_twice() {
        // rustup adds its line to both ~/.profile and ~/.bashrc.
        let tree = FakeTree::new("startup-follow-twice");
        tree.write("/home/u/.profile", b". ~/.bashrc\n. \"$HOME/.cargo/env\"\n");
        tree.write("/home/u/.bashrc", b". \"$HOME/.cargo/env\"\n");
        tree.write("/home/u/.cargo/env", b"export C=1\n");
        let group = login_shell(&places(&tree));
        assert_eq!(
            sourced(&group.files[0]),
            [
                "1: /home/u/.bashrc [Followed]",
                "  1: /home/u/.cargo/env [Followed]",
                "2: /home/u/.cargo/env [Followed]",
            ]
        );
    }

    #[test]
    fn profile_d_is_read_only_if_etc_profile_mentions_it() {
        let tree = FakeTree::new("startup-no-profile-d");
        tree.write("/etc/profile", b"export PATH=/bin\n");
        tree.write("/etc/profile.d/a.sh", b"export A=1\n");
        assert_eq!(listing(&login_shell(&places(&tree))), ["/etc/profile"]);
    }

    #[test]
    fn nothing_there_means_no_files() {
        let tree = FakeTree::new("startup-empty");
        let p = places(&tree);
        assert!(login_shell(&p).files.is_empty());
        assert!(pam(&p).files.is_empty());
        let group = environment_d(&p);
        assert!(group.files.is_empty());
        assert!(group.notes.is_empty());
    }

    #[test]
    fn the_logins_path_is_etc_environments_when_nothing_else_sets_it() {
        let line = "PATH=\"/usr/bin:/bin\"\n";
        let found = |test: &str, files: &[(&str, &str)]| {
            let tree = FakeTree::new(test);
            for (path, text) in files {
                tree.write(path, text.as_bytes());
            }
            login_path(&places(&tree)).map(|layer| {
                let at = layer.location.expect("a line");
                let value = layer.value.expect("a value").to_string_lossy().into_owned();
                (at.file.to_string_lossy().into_owned(), at.line, value)
            })
        };
        let environment = ("/etc/environment", line);
        let expected = Some((
            "/etc/environment".to_string(),
            Some(1),
            "/usr/bin:/bin".to_string(),
        ));
        assert_eq!(found("login-path", &[environment]), expected);
        // Settings of other names there don't matter.
        let pager = ("/home/u/.pam_environment", "PAGER DEFAULT=less\n");
        assert_eq!(found("login-path-pager", &[environment, pager]), expected);

        for (test, file) in [
            ("login-path-user", "/home/u/.pam_environment"),
            ("login-path-conf", "/etc/security/pam_env.conf"),
        ] {
            let other = (file, "PATH DEFAULT=/opt/bin\n");
            assert_eq!(found(test, &[environment, other]), None, "{file}");
        }
        let locale = ("/etc/default/locale", "PATH=/opt/bin\n");
        assert_eq!(found("login-path-locale", &[environment, locale]), None);
        assert_eq!(
            found("login-path-none", &[("/etc/environment", "A=1\n")]),
            None
        );
        assert_eq!(found("login-path-no-file", &[]), None);
    }

    #[test]
    fn pam_files_with_their_formats() {
        let tree = FakeTree::new("startup-pam");
        tree.write("/etc/environment", b"export PATH=\"/usr/bin:/bin\"\n");
        tree.write("/etc/default/locale", b"LANG=en_GB.UTF-8\n");
        tree.write("/etc/security/pam_env.conf", b"# all comments\n");
        tree.write("/home/u/.pam_environment", b"PAGER DEFAULT=less\n");
        let group = pam(&places(&tree));
        assert_eq!(
            listing(&group),
            [
                "/etc/security/pam_env.conf",
                "/etc/environment",
                "/etc/default/locale",
                "/home/u/.pam_environment",
            ]
        );
        assert_eq!(group.files[1].parsed.statements.len(), 1);
        assert_eq!(group.files[1].origin, Origin::SystemEnvironmentFile);
        assert!(group.files[0].parsed.notes.is_empty());
        assert_eq!(group.files[3].parsed.notes, [FileNote::PamEnvConfSettings]);
    }

    #[test]
    fn environment_d_sorts_by_name_and_lets_precedence_replace() {
        let tree = FakeTree::new("startup-envd");
        tree.write("/usr/lib/environment.d/10-vendor.conf", b"A=vendor\n");
        tree.write("/etc/environment.d/10-vendor.conf", b"A=admin\n");
        tree.write("/etc/environment.d/50-mine.conf", b"B=1\n");
        tree.write("/home/u/.config/environment.d/20-user.conf", b"C=1\n");
        tree.write("/etc/environment.d/README", b"not a conf file\n");
        tree.symlink("/usr/lib/environment.d/30-off.conf", "/dev/null");
        tree.write("/etc/environment", b"PATH=/bin\n");
        tree.symlink(
            "/usr/lib/environment.d/99-environment.conf",
            "/etc/environment",
        );
        let group = environment_d(&places(&tree));
        assert_eq!(
            listing(&group),
            [
                "/usr/lib/environment.d/10-vendor.conf [replaced by \
                 /etc/environment.d/10-vendor.conf]",
                "/etc/environment.d/10-vendor.conf",
                "/home/u/.config/environment.d/20-user.conf",
                "/usr/lib/environment.d/30-off.conf [turned off]",
                "/etc/environment.d/50-mine.conf",
                "/usr/lib/environment.d/99-environment.conf",
            ]
        );
        // The link to /etc/environment was followed inside the fake tree.
        assert_eq!(group.files[5].parsed.statements.len(), 1);
    }

    #[test]
    fn the_users_environment_d_folder_follows_xdg_config_home() {
        let tree = FakeTree::new("startup-xdg-config");
        tree.write("/home/u/.config/environment.d/10-default.conf", b"A=1\n");
        tree.write("/home/u/xdg/environment.d/20-xdg.conf", b"B=1\n");
        let mut places = places(&tree);
        places.config_home = PathBuf::from("/home/u/xdg");
        let group = environment_d(&places);
        assert_eq!(listing(&group), ["/home/u/xdg/environment.d/20-xdg.conf"]);
        assert!(group.notes.is_empty());
    }

    #[test]
    fn a_config_home_assumed_says_so() {
        let tree = FakeTree::new("startup-xdg-assumed");
        let mut places = places(&tree);
        places.config_home_assumed = Some("Failed to connect to bus".to_string());
        assert_eq!(
            environment_d(&places).notes,
            [Note::ConfigHomeAssumed {
                assumed: RawText::from("/home/u/.config"),
                message: "Failed to connect to bus".to_string(),
            }]
        );
    }

    #[test]
    fn config_home_from_the_user_managers_environment() {
        let home = Path::new("/home/u");
        let from = |output: &str| config_home_from(output.as_bytes(), home);
        assert_eq!(
            from("HOME=/home/u\nXDG_CONFIG_HOME=/home/u/xdg\nLANG=C\n"),
            Path::new("/home/u/xdg")
        );
        // Unset, empty or relative: systemd's own default.
        for output in [
            "HOME=/home/u\n",
            "XDG_CONFIG_HOME=\n",
            "XDG_CONFIG_HOME=rel/dir\n",
        ] {
            assert_eq!(from(output), Path::new("/home/u/.config"), "{output}");
        }
        // A name that only starts the same is another variable.
        assert_eq!(from("XDG_CONFIG_HOME_X=/x\n"), Path::new("/home/u/.config"));
    }

    #[test]
    fn generators_get_a_note_except_systemds_own() {
        let tree = FakeTree::new("startup-generators");
        let folder = "/usr/lib/systemd/user-environment-generators";
        tree.write(&format!("{folder}/30-systemd-environment-d-generator"), b"");
        tree.write(&format!("{folder}/60-flatpak"), b"");
        let notes = environment_d(&places(&tree)).notes;
        assert_eq!(
            notes,
            [Note::RunsPrograms {
                program: RawText::from(format!("{folder}/60-flatpak").as_str()),
            }]
        );
    }

    /// `places` with a made-up platform whose readers hold `readers` (spec §3: the
    /// manifest, not the code, says what is read).
    fn with_platform(tree: &FakeTree, readers: &str) -> Places {
        let text = format!(
            r#"<platform id="test" name="Test" format="1">
                 <detect os-release-id="test" init="systemd" login-shell="/bin/bash"/>
                 <checked release="1" how="fixtures" fixtures="fixtures/test"/>
                 {readers}
               </platform>"#
        );
        let mut places = places(tree);
        places.platform = Platform::load(&text).unwrap();
        places
    }

    #[test]
    fn the_manifest_decides_what_is_read() {
        let tree = FakeTree::new("startup-manifest");
        tree.write("/etc/profile", b"export A=1\n");
        tree.write("/etc/shellrc", b"export B=1\n");
        tree.write("/etc/shellrc.d/x.sh", b"export C=1\n");
        tree.write("/home/u/.shellrc", b"export D=1\n");
        let places = with_platform(
            &tree,
            r#"<reader name="login-shell" format="shell">
                 <file path="/etc/shellrc"/>
                 <glob path="/etc/shellrc.d/*.sh" order="bytes"/>
                 <file path="~/.shellrc"/>
               </reader>"#,
        );
        assert_eq!(
            listing(&login_shell(&places)),
            ["/etc/shellrc", "/etc/shellrc.d/x.sh", "/home/u/.shellrc"]
        );
        // No such reader in this manifest: nothing read, /etc/environment or not.
        tree.write("/etc/environment", b"E=1\n");
        assert!(pam(&places).files.is_empty());
    }

    #[test]
    fn a_file_listed_as_setting_nothing_isnt_followed() {
        let tree = FakeTree::new("startup-sets-nothing");
        tree.write("/home/u/.profile", b". /usr/share/helpers.sh\n");
        tree.write("/usr/share/helpers.sh", b"helper() { :; }\n");
        let places = with_platform(
            &tree,
            r#"<reader name="login-shell" format="shell">
                 <file path="~/.profile"/>
                 <sets-nothing path="/usr/share/helpers.sh"/>
               </reader>"#,
        );
        let group = login_shell(&places);
        assert_eq!(
            sourced(&group.files[0]),
            ["1: /usr/share/helpers.sh [SetsNothing]"]
        );
    }

    #[test]
    fn an_unreadable_file_is_listed_with_a_note() {
        let tree = FakeTree::new("startup-unreadable");
        tree.write("/home/u/.profile", b"export SECRET=fixture\n");
        tree.lock("/home/u/.profile");
        if std::fs::read(tree.path("/home/u/.profile")).is_ok() {
            eprintln!("skipped: permissions are not enforced for this user");
            return;
        }
        let group = login_shell(&places(&tree));
        assert_eq!(listing(&group), ["/home/u/.profile"]);
        let [FileNote::NotReadable { error }] = group.files[0].parsed.notes.as_slice() else {
            panic!("{:?}", group.files[0].parsed.notes);
        };
        assert_eq!(error.kind, OsErrorKind::PermissionDenied);
        assert!(group.files[0].parsed.statements.is_empty());
    }

    /// Where `action`'s line goes, for the account in `places`: the file as written with
    /// `~`, and the line.
    fn how_to(places: &Places, action: &Action) -> Place {
        let sources = how_to_sources(places);
        place(action, &sources, &|path| places.on_disk(path))
    }

    fn set(name: &str) -> Action {
        Action::Set {
            name: name.into(),
            value: "new".into(),
        }
    }

    fn at(file: &str, line: u32) -> Location {
        Location {
            file: file.into(),
            line: Some(line),
        }
    }

    #[test]
    fn how_to_places_lines_in_both_stock_accounts() {
        for distro in ["ubuntu", "linuxmint"] {
            let tree = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures")
                .join(distro)
                .join("tree");
            let places = Places::fake(tree, PathBuf::from("/home/u")).expect("a known distro");
            let read: Vec<RawText> = terminal_window(&places)
                .files
                .iter()
                .map(|file| file.path.clone())
                .collect();
            assert_eq!(
                read,
                ["/etc/bash.bashrc", "/home/u/.bashrc"].map(RawText::from)
            );

            let new_line = Place::AtEnd {
                file: "/home/u/.profile".into(),
                above: None,
                also_set: Vec::new(),
            };
            assert_eq!(how_to(&places, &set("EDITOR")), new_line, "{distro}");
            let change = Place::Change {
                at: at("/home/u/.bashrc", 19),
            };
            assert_eq!(how_to(&places, &set("HISTSIZE")), change, "{distro}");
            let add = Action::Add {
                name: "PATH".into(),
                folder: "/home/u/.local/bin".into(),
                at_end: false,
            };
            let create = Place::CreateFolder {
                at: at("/home/u/.profile", 26),
            };
            assert_eq!(how_to(&places, &add), create, "{distro}");
            let unset = |name: &str| Action::Unset { name: name.into() };
            assert_eq!(how_to(&places, &unset("EDITOR")), Place::NotSet);
            // Set by the accessibility package's file, for the user manager.
            let there = Place::EnvironmentD {
                at: at("/etc/environment.d/90qt-a11y.conf", 1),
            };
            assert_eq!(how_to(&places, &unset("QT_ACCESSIBILITY")), there);

            // Nothing sets EDITOR again; bash-completion reads two files whose path isn't
            // known. No `eval` is left unrecognised.
            let sources = how_to_sources(&places);
            let folders = |path: &RawText| places.on_disk(path);
            let read_after = after(&set("EDITOR"), &new_line, &sources, &folders);
            assert_eq!(read_after.later, []);
            assert_eq!(read_after.terminals, []);
            assert_eq!(read_after.evals, []);
            let unread: Vec<_> = read_after
                .not_checked
                .iter()
                .map(|f| f.path.to_string_lossy())
                .collect();
            assert_eq!(
                unread,
                ["\"$compat_dir\"/*", "$user_completion"],
                "{distro}"
            );
        }
    }

    #[test]
    fn how_to_sees_what_mints_desktop_runs_later() {
        let fixture = |distro: &str| {
            let tree = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures")
                .join(distro)
                .join("tree");
            Places::fake(tree, PathBuf::from("/home/u")).expect("a known distro")
        };
        // The scripts that mention `name`, by file name.
        let later = |places: &Places, name: &str| {
            let sources = how_to_sources(places);
            let folders = |path: &RawText| places.on_disk(path);
            let action = set(name);
            let place = place(&action, &sources, &folders);
            after(&action, &place, &sources, &folders)
                .desktop
                .map(|desktop| {
                    assert_eq!(desktop.not_checked, []);
                    let scripts: Vec<String> = desktop
                        .mentioned_in
                        .iter()
                        .map(|path| path.to_string_lossy().replace("/etc/X11/Xsession.d/", ""))
                        .collect();
                    scripts.join(" ")
                })
        };
        let mint = fixture("linuxmint");
        for (name, scripts) in [
            ("EDITOR", ""),
            ("JAVA_HOME", ""),
            ("PATH", ""),
            ("LD_LIBRARY_PATH", ""),
            ("QT_ACCESSIBILITY", "90qt-a11y"),
            ("GTK_MODULES", "90atk-adaptor"),
            ("CLUTTER_BACKEND", "99mint"),
            ("GTK_IM_MODULE", "70im-config_launch"),
            ("XDG_CONFIG_DIRS", "60x11-common_xdg_path"),
        ] {
            assert_eq!(later(&mint, name), Some(scripts.into()), "{name}");
        }
        // The server has no desktop.
        assert_eq!(later(&fixture("ubuntu"), "EDITOR"), None);
    }

    #[test]
    fn how_to_names_the_desktop_files_it_didnt_look_into() {
        let tree = FakeTree::new("startup-how-to-desktop");
        tree.write("/etc/X11/Xsession.d/10one", b"export A=1\n");
        tree.write("/etc/X11/Xsession.d/10one.dpkg-old", b"export B=1\n");
        tree.write("/etc/X11/Xsession.d/20two", b"export C=1\n");
        tree.lock("/etc/X11/Xsession.d/20two");
        tree.write("/home/u/.xsessionrc", b"export EDITOR=vim\n");
        let desktop = desktop(&places(&tree)).expect("the scripts' folder is there");
        let scripts: Vec<_> = desktop
            .scripts
            .iter()
            .map(|script| {
                (
                    script.path.to_string_lossy().into_owned(),
                    script.text.is_some(),
                )
            })
            .collect();
        assert_eq!(
            scripts,
            [
                ("/etc/X11/Xsession.d/10one".to_string(), true),
                ("/etc/X11/Xsession.d/20two".to_string(), false),
            ]
        );
        assert_eq!(desktop.others, [RawText::from("/home/u/.xsessionrc")]);
    }

    #[test]
    fn how_to_reads_profile_even_when_bash_reads_another_file() {
        let tree = FakeTree::new("startup-how-to-bash-profile");
        tree.write("/home/u/.bash_profile", b"export EDITOR=vim\n");
        tree.write("/home/u/.profile", b"\nexport EDITOR=nano\n");
        let change = Place::Change {
            at: at("/home/u/.profile", 2),
        };
        assert_eq!(how_to(&places(&tree), &set("EDITOR")), change);
        let instead = |tree: &FakeTree| how_to_sources(&places(tree)).instead.map(|f| f.path);
        assert_eq!(instead(&tree), Some("/home/u/.bash_profile".into()));
        // One that reads `~/.profile` hides nothing.
        tree.write("/home/u/.bash_profile", b". ~/.profile\n");
        assert_eq!(instead(&tree), None);
    }

    #[test]
    fn how_to_unsets_in_the_file_bash_reads_instead() {
        let tree = FakeTree::new("startup-how-to-unset-bash-profile");
        tree.write("/home/u/.bash_profile", b"export EDITOR=vim\n");
        tree.write("/home/u/.profile", b"");
        let delete = Place::Delete {
            at: at("/home/u/.bash_profile", 1),
        };
        let unset = Action::Unset {
            name: "EDITOR".into(),
        };
        assert_eq!(how_to(&places(&tree), &unset), delete);
    }

    #[test]
    fn a_folder_check_for_a_folder_that_is_there_runs_its_line() {
        // As stock `~/.profile` does, with the folder made (spec §7.2, Folder checks).
        let tree = FakeTree::new("startup-folder-check");
        tree.write("/etc/profile", b"export PATH=/usr/bin\n");
        tree.write(
            "/home/u/.profile",
            b"if [ -d \"$HOME/bin\" ] ; then\n    PATH=\"$HOME/bin:$PATH\"\nfi\n",
        );
        tree.write("/home/u/bin/tool", b"");
        let places = places(&tree);
        let group = login_shell(&places);
        let folders = |path: &RawText| places.on_disk(path);
        let vars = stack::assemble_beside(
            &group.files,
            &inherited(&places),
            &stack::Elsewhere::new(),
            Shell::Interactive,
            Some(&folders),
        );
        let path = vars
            .iter()
            .find(|var| var.name.to_string_lossy() == "PATH")
            .expect("PATH is set");
        let winner = path.winner().expect("PATH has a value");
        assert_eq!(winner.location.as_ref().and_then(|at| at.line), Some(2));
        assert_eq!(winner.value, Some(RawText::from("/home/u/bin:/usr/bin")));
        // The folder is there, so the line runs: no "may not run" left on it.
        assert_eq!(winner.doubts, []);
    }

    #[test]
    fn an_unreadable_folder_gives_a_note() {
        let tree = FakeTree::new("startup-unreadable-folder");
        tree.write("/etc/environment.d/10-a.conf", b"A=1\n");
        tree.lock("/etc/environment.d");
        if std::fs::read_dir(tree.path("/etc/environment.d")).is_ok() {
            eprintln!("skipped: permissions are not enforced for this user");
            return;
        }
        let group = environment_d(&places(&tree));
        assert!(group.files.is_empty());
        let [Note::FolderNotReadable { folder, error }] = group.notes.as_slice() else {
            panic!("{:?}", group.notes);
        };
        assert_eq!(folder, &RawText::from("/etc/environment.d"));
        assert_eq!(error.kind, OsErrorKind::PermissionDenied);
    }

    #[test]
    fn the_login_names_have_the_accounts_values() {
        let tree = FakeTree::new("login-names");
        tree.write("/etc/passwd", b"sam:x:1000:1000::/home/u:/bin/bash\n");
        let ubuntu = platform::built_in()
            .into_iter()
            .find(|p| p.id == "ubuntu")
            .unwrap();
        let places = Places::with_platform(tree.root.clone(), "/home/u".into(), ubuntu.clone());
        let shown = |names: Vec<(RawText, Option<RawText>)>| -> Vec<String> {
            names
                .iter()
                .map(|(name, value)| {
                    let value = value.as_ref().map(|value| value.to_string_lossy());
                    format!("{}={}", name.to_string_lossy(), value.unwrap_or("?".into()))
                })
                .collect()
        };
        assert_eq!(
            shown(set_by_every_login(&places)),
            [
                "HOME=/home/u",
                "LOGNAME=sam",
                "PATH=?",
                "SHELL=/bin/bash",
                "USER=sam"
            ]
        );
        // An account that isn't in /etc/passwd: its home folder is all that's known.
        let places = Places::with_platform(tree.root.clone(), "/home/other".into(), ubuntu);
        assert_eq!(
            shown(inherited(&places)),
            [
                "HOME=/home/other",
                "LOGNAME=?",
                "MAIL=?",
                "PATH=?",
                "SHELL=?",
                "USER=?"
            ]
        );
    }

    #[test]
    fn a_files_owner_is_told_by_where_it_is() {
        let tree = FakeTree::new("owner");
        tree.write("/etc/environment", b"");
        tree.write("/etc/locale.conf", b"");
        tree.symlink("/etc/default/locale", "../locale.conf");
        tree.symlink(
            "/usr/lib/environment.d/99-environment.conf",
            "/etc/environment",
        );
        let ubuntu = platform::built_in()
            .into_iter()
            .find(|p| p.id == "ubuntu")
            .unwrap();
        let places = Places::with_platform(tree.root.clone(), "/home/u".into(), ubuntu);
        let owner = |path: &str| places.owner(&RawText::from(path));
        for (path, expected) in [
            ("/home/u/.profile", Owner::Yours),
            // Though rustup made it: the tag says where, not who wrote it.
            ("/home/u/.cargo/env", Owner::Yours),
            ("/etc/profile", Owner::System),
            // Not named by the manifest: read by /etc/profile.
            ("/etc/bash.bashrc", Owner::System),
            // Named, though not directly in /etc.
            ("/etc/security/pam_env.conf", Owner::System),
            // Links, by the file they lead to.
            ("/etc/default/locale", Owner::System),
            ("/usr/lib/environment.d/99-environment.conf", Owner::System),
            ("/etc/profile.d/apps-bin-path.sh", Owner::App),
            ("/usr/bin/byobu-launch", Owner::App),
            // Another account's home folder isn't yours.
            ("/home/user/.profile", Owner::App),
        ] {
            assert_eq!(owner(path), expected, "{path}");
        }
    }
}
