//! Finding Node for the page's build (spec §4), shared by `build.rs` and its tests in
//! `tests/find_node.rs`.
//!
//! A build started by an IDE from the desktop menu never reads `~/.bashrc`, where nvm puts
//! its Node on the PATH, so the build looks for nvm's copy itself: the version `.nvmrc`
//! names comes first, so the build uses the project's Node whatever the PATH holds; then
//! `node` on the PATH, for setups without nvm.
//!
//! It only reads the folders it's given, so the tests can hand it fake ones.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Where Node is, or, when it can't be found, one line per place looked and what was
/// there, for the build's error message.
///
/// `nvm_dir` is nvm's folder (`$NVM_DIR`, or `~/.nvm`), `nvmrc` the text of `.nvmrc`,
/// `path` the value of `PATH`; each may be missing.
pub fn find_node(
    nvm_dir: Option<&Path>,
    nvmrc: Option<&str>,
    path: Option<&OsStr>,
) -> Result<PathBuf, Vec<String>> {
    let mut looked = Vec::new();

    match (nvm_dir, nvmrc.map(str::trim)) {
        (Some(nvm_dir), Some(wanted)) => match version(wanted) {
            Some(wanted_version) => {
                let folder = nvm_dir.join("versions").join("node");
                if let Some(node) = newest_nvm_node(&folder, &wanted_version) {
                    return Ok(node);
                }
                looked.push(format!("{}: no Node {wanted} installed", folder.display()));
            }
            None => looked.push(format!(
                "nvm: `.nvmrc` says `{wanted}`, which isn't a version number, so nvm's folder \
                 wasn't searched"
            )),
        },
        (None, _) => looked.push("nvm: no home folder, so no nvm folder to search".to_string()),
        (_, None) => looked.push("nvm: no `.nvmrc` to say which version".to_string()),
    }

    if let Some(path) = path {
        // `split_paths` cuts PATH at its `:`s.
        for dir in std::env::split_paths(path) {
            let node = dir.join("node");
            if is_executable(&node) {
                return Ok(node);
            }
        }
    }
    looked.push("`node` on the PATH: not found".to_string());

    Err(looked)
}

/// The newest `<folder>/v<version>/bin/node` whose version starts with `wanted`'s numbers
/// (`26` matches `v26.15.0`, but not `v260.0.0`).
fn newest_nvm_node(folder: &Path, wanted: &[u64]) -> Option<PathBuf> {
    let entries = fs::read_dir(folder).ok()?;
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let found = version(name.to_str()?)?;
            let node = entry.path().join("bin").join("node");
            (found.starts_with(wanted) && is_executable(&node)).then_some((found, node))
        })
        // `Vec<u64>`s compare number by number, so 26.15.0 is newer than 26.9.0
        // (as text, "9" would sort after "15").
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, node)| node)
}

/// `v26.15.0`, `26.15` or `26` as its numbers; `None` for anything else (`lts/*`, `node`).
fn version(text: &str) -> Option<Vec<u64>> {
    let numbers = text.strip_prefix('v').unwrap_or(text);
    numbers.split('.').map(|part| part.parse().ok()).collect()
}

/// A file that someone may run (any of the three execute bits).
fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}
