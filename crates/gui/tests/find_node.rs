//! Finding Node for the build (`build/node.rs`), on fake nvm folders and PATHs in the temp
//! folder, so no test depends on what this machine has installed.

// The build script's own module, compiled again here: Cargo never runs tests inside
// build.rs, so the code lives in a file both can include.
#[path = "../build/node.rs"]
mod node;

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// A folder in the temp folder, removed when dropped (even when the test fails).
struct Tree(PathBuf);

impl Tree {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "enviromentat-gui-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Tree(root)
    }

    /// Writes an empty file at `path`, executable when `executable` is set.
    fn file(&self, path: &str, executable: bool) -> PathBuf {
        let real = self.0.join(path);
        fs::create_dir_all(real.parent().unwrap()).unwrap();
        fs::write(&real, "").unwrap();
        let mode = if executable { 0o755 } else { 0o644 };
        fs::set_permissions(&real, fs::Permissions::from_mode(mode)).unwrap();
        real
    }

    fn nvm(&self) -> PathBuf {
        self.0.join("nvm")
    }

    /// A PATH made of these folders in the tree.
    fn path_var(&self, dirs: &[&str]) -> OsString {
        std::env::join_paths(dirs.iter().map(|dir| self.0.join(dir))).unwrap()
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn find(nvm: &Path, nvmrc: Option<&str>, path: &OsString) -> Result<PathBuf, Vec<String>> {
    node::find_node(Some(nvm), nvmrc, Some(path.as_os_str()))
}

#[test]
fn nvm_s_node_for_the_nvmrc_version_comes_first() {
    let tree = Tree::new("nvm-first");
    let wanted = tree.file("nvm/versions/node/v26.15.0/bin/node", true);
    tree.file("bin/node", true);
    let path = tree.path_var(&["bin"]);

    assert_eq!(find(&tree.nvm(), Some("26\n"), &path), Ok(wanted));
}

#[test]
fn the_newest_matching_version_wins_compared_as_numbers() {
    let tree = Tree::new("newest");
    tree.file("nvm/versions/node/v26.9.0/bin/node", true);
    let wanted = tree.file("nvm/versions/node/v26.15.0/bin/node", true);
    tree.file("nvm/versions/node/v27.0.0/bin/node", true);
    // 260 starts with the characters "26", but isn't version 26.
    tree.file("nvm/versions/node/v260.0.0/bin/node", true);

    assert_eq!(find(&tree.nvm(), Some("26"), &OsString::new()), Ok(wanted));
}

#[test]
fn a_fuller_nvmrc_version_narrows_the_match() {
    let tree = Tree::new("fuller");
    let wanted = tree.file("nvm/versions/node/v26.9.1/bin/node", true);
    tree.file("nvm/versions/node/v26.15.0/bin/node", true);

    assert_eq!(
        find(&tree.nvm(), Some("v26.9"), &OsString::new()),
        Ok(wanted)
    );
}

#[test]
fn without_the_nvmrc_version_the_path_s_node_is_used() {
    let tree = Tree::new("path-fallback");
    tree.file("nvm/versions/node/v24.1.0/bin/node", true);
    tree.file("empty/README", false);
    let wanted = tree.file("bin/node", true);
    let path = tree.path_var(&["empty", "bin"]);

    assert_eq!(find(&tree.nvm(), Some("26"), &path), Ok(wanted));
}

#[test]
fn a_node_on_the_path_that_isn_t_executable_is_skipped() {
    let tree = Tree::new("not-executable");
    tree.file("first/node", false);
    let wanted = tree.file("second/node", true);
    let path = tree.path_var(&["first", "second"]);

    assert_eq!(find(&tree.nvm(), None, &path), Ok(wanted));
}

#[test]
fn when_nothing_is_found_it_says_where_it_looked() {
    let tree = Tree::new("nothing");
    let path = tree.path_var(&["bin"]);

    let looked = find(&tree.nvm(), Some("26"), &path).unwrap_err();

    assert_eq!(looked.len(), 2, "{looked:?}");
    assert!(looked[0].contains("Node 26"), "{}", looked[0]);
    assert!(
        looked[0].contains(&tree.nvm().display().to_string()),
        "{}",
        looked[0]
    );
    assert!(looked[1].contains("PATH"), "{}", looked[1]);
}

#[test]
fn an_nvmrc_alias_is_said_to_be_unsupported_and_the_path_is_tried() {
    let tree = Tree::new("alias");
    tree.file("nvm/versions/node/v26.15.0/bin/node", true);

    let looked = find(&tree.nvm(), Some("lts/*"), &OsString::new()).unwrap_err();

    assert!(looked[0].contains("lts/*"), "{}", looked[0]);
    assert!(looked[1].contains("PATH"), "{}", looked[1]);
}

#[test]
fn no_nvm_folder_and_no_nvmrc_still_looks_on_the_path() {
    let tree = Tree::new("no-nvm");
    let wanted = tree.file("bin/node", true);
    let path = tree.path_var(&["bin"]);

    assert_eq!(
        node::find_node(None, None, Some(path.as_os_str())),
        Ok(wanted)
    );
}
