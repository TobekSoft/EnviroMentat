//! The flat view on Ubuntu 24.04's stock startup files (`fixtures/ubuntu/tree`; spec §13).

use std::path::{Path, PathBuf};

use enviromentat_collect_local::startup::Places;
use enviromentat_core::model::{Context, Host, Role, SkipReason, Source, UserMode};
use enviromentat_view::{Reveal, flat};

/// Spec §7.2: `/etc/environment` has `/snap/bin`, so snapd's `apps-bin-path.sh` doesn't
/// add it again.
#[test]
fn snapds_folder_is_in_path_once() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ubuntu/tree");
    let places = Places::fake(root, PathBuf::from("/home/u")).expect("detected");
    let request = flat::Request {
        context: Context {
            host: Host::Local,
            user: UserMode::Current,
            source: Source::Terminal,
        },
        reveal: Reveal::None,
        filter: None,
    };
    let view = flat::flat(&places, None, &request).unwrap();
    let path = view
        .rows
        .iter()
        .find(|row| row.name.as_bytes() == b"PATH")
        .expect("PATH has a row");
    let entries = path.entries.as_ref().expect("a list");
    let snap = entries.iter().filter(|e| e.shown == "/snap/bin").count();
    assert_eq!(snap, 1);
    // The line is still in the stack, with why it doesn't run.
    let line = path
        .stack
        .iter()
        .find(|layer| {
            let at = layer.at.as_ref().map(|at| at.words.as_str());
            at == Some("/etc/profile.d/apps-bin-path.sh:5")
        })
        .expect("snapd's line is in the stack");
    assert!(matches!(
        line.role.fact,
        Role::NotRead(SkipReason::InListAlready { .. })
    ));
}
