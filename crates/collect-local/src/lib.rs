//! Gathers a `Snapshot` from this machine, as the current user (spec §7.1).
//!
//! The parsing is `core`'s; this crate only reads, and converts what the OS gives
//! (`OsString`, paths) into `RawText` at the edge (spec §5).

use std::ffi::OsString;
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::path::Path;
use std::time::SystemTime;

use enviromentat_core::RawText;
use enviromentat_core::environ::{self, Environ};
use enviromentat_core::model::{Context, Host, Note, Pid, Snapshot, Source, SystemInfo, UserMode};

pub mod platform;
pub mod startup;
pub mod system;

/// Why a process's environment couldn't be read.
//
// `thiserror` writes the `Display` and `Error` impls from the `#[error]` lines; a field
// named `source` becomes the underlying cause (`Error::source`).
#[derive(Debug, thiserror::Error)]
pub enum CollectError {
    #[error("process {pid} doesn't exist (it may have exited)")]
    NoSuchProcess { pid: Pid },
    #[error("process {pid}'s settings are not readable as this user")]
    NotReadable { pid: Pid },
    #[error("couldn't read process {pid}'s settings: {source}")]
    Io { pid: Pid, source: io::Error },
}

/// This program's own environment, as it is now.
pub fn own_environment() -> Snapshot {
    // `vars_os` rather than `vars`: `vars` panics on a value that isn't UTF-8.
    let pairs = std::env::vars_os().map(|(name, value)| (raw(name), raw(value)));
    let environ = environ::from_pairs(pairs);
    snapshot(Source::Process(std::process::id()), environ, Vec::new())
}

/// The environment process `pid` started with, from `/proc`.
pub fn process_environment(pid: Pid) -> Result<Snapshot, CollectError> {
    process_environment_in(Path::new("/proc"), pid)
}

/// As [`process_environment`], with `proc_root` in place of `/proc`, so tests can use a
/// fake tree.
pub fn process_environment_in(proc_root: &Path, pid: Pid) -> Result<Snapshot, CollectError> {
    let path = proc_root.join(pid.to_string()).join("environ");
    let bytes = std::fs::read(&path).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => CollectError::NoSuchProcess { pid },
        io::ErrorKind::PermissionDenied => CollectError::NotReadable { pid },
        _ => CollectError::Io { pid, source: error },
    })?;

    let environ = environ::parse_environ(&bytes);
    let mut notes = vec![Note::StartedWith];
    if bytes.is_empty() {
        notes.push(Note::NoSettings);
    }
    Ok(snapshot(Source::Process(pid), environ, notes))
}

/// A snapshot of the current user's view of `source` on this machine, captured now.
fn snapshot(source: Source, environ: Environ, mut notes: Vec<Note>) -> Snapshot {
    // The environment's own notes (malformed entries, repeated names) come after the
    // general ones.
    notes.extend(environ.notes);
    Snapshot {
        captured_at: SystemTime::now(),
        context: Context {
            host: Host::Local,
            user: UserMode::Current,
            source,
        },
        // Detecting the system is a later step; until then, every field reads "unknown".
        system: SystemInfo::default(),
        vars: environ.vars,
        notes,
    }
}

/// An `OsString`'s bytes as `RawText`. On Linux an `OsString` is any bytes, so nothing
/// is lost.
fn raw(text: OsString) -> RawText {
    RawText::from(text.into_vec())
}

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::FakeTree;
    use std::fs;
    use std::path::PathBuf;

    /// A fake `/proc` with `<pid>/environ` holding `environ`.
    fn add(proc: &FakeTree, pid: Pid, environ: &[u8]) -> PathBuf {
        proc.write(&format!("/{pid}/environ"), environ)
    }

    fn names(snapshot: &Snapshot) -> Vec<String> {
        snapshot
            .vars
            .iter()
            .map(|var| var.name.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn reads_a_process_environment() {
        let proc = FakeTree::new("proc-reads");
        add(&proc, 42, b"LANG=C\0PATH=/bin\0");
        let snapshot = process_environment_in(&proc.root, 42).unwrap();
        assert_eq!(names(&snapshot), ["LANG", "PATH"]);
        assert_eq!(
            snapshot.context,
            Context {
                host: Host::Local,
                user: UserMode::Current,
                source: Source::Process(42),
            }
        );
    }

    #[test]
    fn says_the_values_are_from_when_the_process_started() {
        let proc = FakeTree::new("proc-started");
        add(&proc, 7, b"A=1\0");
        let snapshot = process_environment_in(&proc.root, 7).unwrap();
        assert_eq!(snapshot.notes, [Note::StartedWith]);
    }

    #[test]
    fn an_empty_environment_is_explained() {
        let proc = FakeTree::new("proc-empty");
        add(&proc, 2, b"");
        let snapshot = process_environment_in(&proc.root, 2).unwrap();
        assert!(snapshot.vars.is_empty());
        assert!(snapshot.notes.contains(&Note::NoSettings));
    }

    #[test]
    fn the_parsers_notes_are_kept() {
        let proc = FakeTree::new("proc-parser-notes");
        add(&proc, 9, b"A=1\0junk\0");
        let snapshot = process_environment_in(&proc.root, 9).unwrap();
        assert!(snapshot.notes.contains(&Note::Malformed { count: 1 }));
    }

    #[test]
    fn a_missing_process_is_no_such_process() {
        let proc = FakeTree::new("proc-missing");
        let error = process_environment_in(&proc.root, 1234).unwrap_err();
        assert!(matches!(error, CollectError::NoSuchProcess { pid: 1234 }));
    }

    #[test]
    fn an_unreadable_environment_is_not_readable_not_empty() {
        let proc = FakeTree::new("proc-unreadable");
        let file = add(&proc, 5, b"SECRET=fixture\0");
        proc.lock("/5/environ");
        if fs::read(&file).is_ok() {
            // Running as root, which reads anything: this case can't be set up here.
            eprintln!("skipped: permissions are not enforced for this user");
            return;
        }
        let error = process_environment_in(&proc.root, 5).unwrap_err();
        assert!(matches!(error, CollectError::NotReadable { pid: 5 }));
        assert_eq!(
            error.to_string(),
            "process 5's settings are not readable as this user"
        );
    }

    #[test]
    fn other_read_errors_keep_their_cause() {
        let proc = FakeTree::new("proc-other-error");
        // A folder where the file should be: reading it fails, but not with
        // "not found" or "permission denied".
        fs::create_dir_all(proc.root.join("3").join("environ")).unwrap();
        let error = process_environment_in(&proc.root, 3).unwrap_err();
        assert!(
            matches!(error, CollectError::Io { pid: 3, .. }),
            "{error:?}"
        );
        assert!(std::error::Error::source(&error).is_some());
    }

    #[test]
    fn os_strings_convert_without_loss() {
        let os = OsString::from_vec(b"caf\xe9".to_vec());
        assert_eq!(raw(os).as_bytes(), b"caf\xe9");
    }
}
