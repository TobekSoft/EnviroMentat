//! A fake file tree for tests, so no test reads the real machine (spec §13).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// A folder in the system's temp folder, deleted when dropped.
///
/// Written here rather than adding the `tempfile` crate: tests only need a folder per
/// test, and each name is unique (this process's id plus the test's name).
pub struct FakeTree {
    pub root: PathBuf,
}

impl FakeTree {
    pub fn new(test_name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "enviromentat-test-{}-{test_name}",
            std::process::id()
        ));
        // Left over from an earlier run that was killed: start clean. An error here
        // just means there was nothing to remove.
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        FakeTree { root }
    }

    /// Where `path` (written as on a real system, `/etc/profile`) is in the tree.
    pub fn path(&self, path: &str) -> PathBuf {
        self.root.join(path.trim_start_matches('/'))
    }

    /// Writes a file, making its folders.
    pub fn write(&self, path: &str, content: &[u8]) -> PathBuf {
        let real = self.path(path);
        fs::create_dir_all(real.parent().unwrap()).unwrap();
        fs::write(&real, content).unwrap();
        real
    }

    /// Makes a symbolic link at `path` pointing to `target` (as written: an absolute
    /// target means the fake system's path, as the collector reads it).
    pub fn symlink(&self, path: &str, target: &str) {
        let real = self.path(path);
        fs::create_dir_all(real.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, real).unwrap();
    }

    /// Takes away all permissions, to test unreadable files and folders.
    pub fn lock(&self, path: &str) {
        fs::set_permissions(self.path(path), fs::Permissions::from_mode(0o000)).unwrap();
    }
}

// `Drop` runs when the value goes out of scope, even when the test fails, so the folder
// is always cleaned up.
impl Drop for FakeTree {
    fn drop(&mut self) {
        unlock_all(&self.root);
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Gives back permissions taken by `lock`, or removing the tree would fail.
fn unlock_all(path: &Path) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return;
    };
    if metadata.file_type().is_symlink() {
        return;
    }
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    if metadata.is_dir()
        && let Ok(entries) = fs::read_dir(path)
    {
        for entry in entries.flatten() {
            unlock_all(&entry.path());
        }
    }
}
