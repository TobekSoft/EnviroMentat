//! Reading a file so that it can be written back safely, and writing it (spec §10): each
//! check comes before the write it guards.

use std::ffi::OsString;
use std::fs::{self, File, Metadata, OpenOptions, Permissions};
use std::io::{self, Write as _};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use enviromentat_collect_local::startup::Places;
use enviromentat_core::RawText;
use enviromentat_core::path_folders::WhyNot;

/// A file as it was read, for [`replace`] to know nothing else has changed it since.
pub struct Read {
    /// Where it really is (under a fake tree's root in tests).
    pub path: PathBuf,
    /// Its path on the system.
    pub shown: RawText,
    /// `None`: it doesn't exist.
    pub text: Option<Vec<u8>>,
    permissions: Option<Permissions>,
}

/// Reads the file at `path` (as on the system), if it is one the app may replace: a plain
/// file, the user's own, that they can write to.
pub fn read(places: &Places, path: &Path) -> Result<Read, WhyNot> {
    let shown = raw(path);
    let real = places.real(path);
    // Not following a link: replacing it would turn it into a plain file.
    let metadata = match fs::symlink_metadata(&real) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Read {
                path: real,
                shown,
                text: None,
                permissions: None,
            });
        }
        Err(error) => return Err(failed(error)),
    };
    if metadata.is_symlink() {
        return Err(WhyNot::IsALink(shown));
    }
    let writable = metadata.is_file()
        && Some(metadata.uid()) == my_uid()
        && OpenOptions::new().append(true).open(&real).is_ok();
    if !writable {
        return Err(WhyNot::NotWritable(shown));
    }
    Ok(Read {
        text: Some(fs::read(&real).map_err(failed)?),
        path: real,
        shown,
        permissions: Some(metadata.permissions()),
    })
}

/// Writes `text` in place of `file` in one step: to a new file beside it, which then takes
/// its name. So the file is always whole: the old text or the new.
pub fn replace(file: &Read, text: &[u8]) -> Result<(), WhyNot> {
    let new = free_name(&file.path, ".enviromentat-new");
    let written = write_new(&new, text, file.permissions.as_ref())
        .map_err(failed)
        .and_then(|()| {
            // The last moment before the one step that counts.
            if as_it_was(file) {
                fs::rename(&new, &file.path).map_err(failed)
            } else {
                Err(WhyNot::ChangedMeanwhile)
            }
        });
    if written.is_err() {
        // Ours, made above; nothing else can be done if this fails too.
        let _ = fs::remove_file(&new);
    }
    written
}

/// Keeps `file` as it was, at `copy`. Never writes over a file that is there.
pub fn keep_copy(file: &Read, copy: &Path) -> Result<(), WhyNot> {
    let text = file.text.as_deref().unwrap_or_default();
    write_new(copy, text, file.permissions.as_ref()).map_err(failed)
}

/// Undoes a [`replace`], as well as it can: the change that led here has failed already.
pub fn put_back(file: &Read) {
    let _ = match &file.text {
        Some(text) => {
            let new = free_name(&file.path, ".enviromentat-new");
            write_new(&new, text, file.permissions.as_ref())
                .and_then(|()| fs::rename(&new, &file.path))
        }
        None => fs::remove_file(&file.path),
    };
}

/// `path` with `ending` added, and a number when that name is taken.
pub fn free_name(path: &Path, ending: &str) -> PathBuf {
    let with = |number: Option<u32>| {
        let mut name = OsString::from(path);
        name.push(ending);
        if let Some(number) = number {
            name.push(format!("-{number}"));
        }
        PathBuf::from(name)
    };
    let taken = |path: &PathBuf| fs::symlink_metadata(path).is_ok();
    std::iter::once(None)
        .chain((2..).map(Some))
        .map(with)
        .find(|path| !taken(path))
        // `2..` doesn't end, so there is always one.
        .unwrap_or_else(|| with(None))
}

fn write_new(path: &Path, text: &[u8], permissions: Option<&Permissions>) -> io::Result<()> {
    // `create_new`: fails when the name is taken, by a link included. Private until it has
    // the permissions of the file it stands for.
    let mut file: File = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text)?;
    if let Some(permissions) = permissions {
        file.set_permissions(permissions.clone())?;
    }
    // On the disk before it takes the old file's place, so a power cut can't leave it empty.
    file.sync_all()
}

fn as_it_was(file: &Read) -> bool {
    match (fs::symlink_metadata(&file.path), &file.text) {
        (Ok(now), Some(text)) => {
            now.is_file() && fs::read(&file.path).is_ok_and(|read| read == *text)
        }
        (Err(error), None) => error.kind() == io::ErrorKind::NotFound,
        _ => false,
    }
}

/// Whether `sh` finds no mistake in `text`: `-n` reads it and runs nothing.
pub fn sh_reads(text: &[u8]) -> Result<bool, WhyNot> {
    let mut sh = Command::new("/bin/sh")
        .arg("-n")
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed)?;
    // Taken out of `sh` and dropped at the end of the block, which closes it: `sh` waits
    // for the end of its input.
    if let Some(mut input) = sh.stdin.take() {
        // It stops reading at a mistake, so a write that fails says nothing by itself.
        let _ = input.write_all(text);
    }
    Ok(sh.wait().map_err(failed)?.success())
}

/// Whether every account can write to `folder`. Not its group: on Ubuntu and Mint each
/// account has a group of its own, which may write to all its folders.
pub fn others_can_write(places: &Places, folder: &RawText) -> bool {
    let path = Path::new(std::ffi::OsStr::from_bytes(folder.as_bytes()));
    fs::metadata(places.real(path)).is_ok_and(|metadata| metadata.mode() & 0o002 != 0)
}

/// Whether the window runs as root. `/proc/self` belongs to whoever runs the program.
/// Unknown counts as yes: then nothing is written.
pub fn am_root() -> bool {
    my_uid().is_none_or(|uid| uid == 0)
}

fn my_uid() -> Option<u32> {
    fs::metadata("/proc/self").ok().as_ref().map(Metadata::uid)
}

/// A real path as it is on the system: without a fake tree's root.
pub fn on_system(places: &Places, real: &Path) -> RawText {
    match real.strip_prefix(&places.root) {
        Ok(rest) => raw(&Path::new("/").join(rest)),
        Err(_) => raw(real),
    }
}

pub fn raw(path: &Path) -> RawText {
    RawText::from(path.as_os_str().as_bytes())
}

pub fn failed(error: io::Error) -> WhyNot {
    WhyNot::Failed(error.to_string())
}
