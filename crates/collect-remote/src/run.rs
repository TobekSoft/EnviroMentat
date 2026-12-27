//! Runs `ssh` with limits: on the time it takes, and on how much it may say.

use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use enviromentat_core::server::Trouble;

/// How a program ended.
#[derive(Debug)]
pub struct Ended {
    /// `None`: ended by a signal.
    pub code: Option<i32>,
    pub out: Vec<u8>,
    /// Its messages (stderr).
    pub said: String,
}

/// Far more than any view; an endless answer stops here.
const MOST: u64 = 32 * 1024 * 1024;

/// Makes `folder` for this user only, or checks that it is.
pub fn private_folder(folder: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    let found = fs::symlink_metadata(folder)?;
    // A process's own folder in /proc belongs to its user.
    let me = fs::metadata("/proc/self")?.uid();
    if !found.is_dir() || found.uid() != me || found.permissions().mode() & 0o077 != 0 {
        let message = format!("{} is open to other users", folder.display());
        return Err(io::Error::other(message));
    }
    Ok(())
}

/// Runs `command` to its end, its input from the file `input`, its output kept if
/// `answers`. `said`: where its messages are kept meanwhile. In a file, not a pipe: the
/// connection a login leaves running could hold a pipe open, and reading it would never
/// end. A login gives no output for the same reason.
pub fn run(
    mut command: Command,
    input: Option<&Path>,
    answers: bool,
    limit: Duration,
    said: &Path,
) -> Result<Ended, Trouble> {
    let failed = |error: io::Error| Trouble::NoAnswer(error.to_string());
    let stdin = match input {
        Some(path) => Stdio::from(File::open(path).map_err(|_| Trouble::NoProgramHere)?),
        None => Stdio::null(),
    };
    let mut child = command
        .stdin(stdin)
        .stdout(if answers {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(File::create(said).map_err(failed)?)
        .spawn()
        .map_err(failed)?;
    // Read on a thread of its own, so that a program that says a lot never waits for us
    // while we wait for it. `move` gives the thread the pipe.
    let pipe = child.stdout.take();
    let reader = thread::spawn(move || {
        let mut out = Vec::new();
        if let Some(pipe) = pipe {
            // An error ends the answer where it is; the exit code says what to make of it.
            let _ = pipe.take(MOST).read_to_end(&mut out);
        }
        out
    });
    let end = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(failed)? {
            break status;
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Trouble::TooSlow);
        }
        thread::sleep(Duration::from_millis(20));
    };
    let mut messages = Vec::new();
    if let Ok(file) = File::open(said) {
        let _ = file.take(64 * 1024).read_to_end(&mut messages);
    }
    Ok(Ended {
        code: status.code(),
        out: reader.join().unwrap_or_default(),
        said: String::from_utf8_lossy(&messages).trim().to_string(),
    })
}
