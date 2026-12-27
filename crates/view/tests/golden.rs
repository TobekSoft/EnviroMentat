//! Golden files (spec §4, guard 4): each view's JSON, built from the made-up tree in
//! `fixtures/golden/tree`, is compared with a committed file, so any change in a view's
//! shape shows as a diff in review. After a deliberate change, rewrite them with
//! `UPDATE_GOLDEN=1 cargo test -p enviromentat-view --test golden` and review the diff.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use enviromentat_collect_local::startup::Places;
use enviromentat_core::how_to::Action;
use enviromentat_core::model::{Context, Host, Source, UserMode};
use enviromentat_view::{Reveal, files, flat, how_to};

fn fixtures() -> PathBuf {
    // `CARGO_MANIFEST_DIR` is this crate's folder; the fixtures are at the workspace root.
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden")
}

fn places() -> Places {
    Places::fake(fixtures().join("tree"), PathBuf::from("/home/u")).expect("detected as Ubuntu")
}

/// Compares `view`'s JSON with the golden file `name`, or rewrites it if asked.
fn check(name: &str, view: &impl serde::Serialize) {
    let path = fixtures().join(name);
    let json = serde_json::to_string_pretty(view).unwrap() + "\n";
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        fs::write(&path, &json).unwrap();
        return;
    }
    let golden = fs::read_to_string(&path).unwrap_or_default();
    assert!(
        golden == json,
        "{name} differs from the view's JSON. If the change is meant, rewrite it with \
         UPDATE_GOLDEN=1 and review the diff.\n--- now ---\n{json}"
    );
}

#[test]
fn startup_files_view() {
    let view = files::startup_files(&places(), &Reveal::None);
    check("startup-files.json", &view);
}

#[test]
fn flat_view() {
    let terminal = Context {
        host: Host::Local,
        user: UserMode::Current,
        source: Source::Terminal,
    };
    let request = flat::Request {
        context: terminal,
        reveal: Reveal::None,
        filter: None,
    };
    let mut view = flat::flat(&places(), Some(OsStr::new("x11")), &request).unwrap();
    // The capture time differs on every run.
    view.captured_at = 0;
    check("flat.json", &view);
}

#[test]
fn how_to_view() {
    let action = Action::Set {
        name: "GH_TOKEN".into(),
        value: "$HOME/fixture-secret".into(),
    };
    let view = how_to::how_to(&places(), &action, &Reveal::None);
    check("how-to.json", &view);
}

#[test]
fn the_golden_files_hold_no_secret() {
    for name in ["startup-files.json", "flat.json", "how-to.json"] {
        let text = fs::read_to_string(fixtures().join(name)).unwrap();
        assert!(!text.contains("fixture-secret"), "{name}");
    }
}
