//! Each built-in manifest checked against its own fixtures (spec §3): what it claims
//! about files is checked, not trusted.

use std::path::PathBuf;

use enviromentat_collect_local::platform::{self, Platform};

/// The fixture tree each `<checked>` release names, from the repository's root.
fn trees(platform: &Platform) -> Vec<PathBuf> {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    platform
        .checked
        .iter()
        .map(|checked| repo.join(&checked.fixtures).join("tree"))
        .collect()
}

#[test]
fn every_checked_release_has_its_fixtures() {
    for platform in platform::built_in() {
        for tree in trees(&platform) {
            assert!(tree.is_dir(), "{}: no {}", platform.id, tree.display());
        }
    }
}

/// The checks spec §3 asks for, the same `manifest check` runs: each `<sets-nothing>`
/// file, parsed whole, sets no variable and reads no other file
/// (`platform::check_sets_nothing`, unit-tested on made-up files); each
/// `<reads-the-above>` program is there; the tree is detected as this manifest, with a
/// release `<checked>` lists.
#[test]
fn every_claim_holds_for_the_fixtures() {
    for platform in platform::built_in() {
        for tree in trees(&platform) {
            let claims = platform::check_against(&platform, &tree);
            assert_eq!(claims, [], "{}: {}", platform.id, tree.display());
        }
    }
}
