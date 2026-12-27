//! The GUI's build step, in two parts:
//!
//! 1. The page's TypeScript (spec §4): `ts/` compiled to plain ES modules in `ui/js/`, and
//!    everything type-checked, the golden views included, against the page's types.
//! 2. Tauri's: reads `tauri.conf.json` and `capabilities/`, and makes one permission per
//!    command named here (`allow-view`, …). Only those commands can be called from the
//!    page, and only where a capability grants them (spec §4).
//!
//! The page comes first, because Tauri embeds `ui/` as it is when the crate compiles.

// In its own file so `tests/find_node.rs` can test it: Cargo never runs tests in build.rs.
#[path = "build/node.rs"]
mod node;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    page();
    let commands = tauri_build::AppManifest::new().commands(&[
        "labels",
        "view",
        "files",
        "layout",
        "save_layout",
        "path_state",
        "change_path",
        "servers",
        "add_server",
        "remove_server",
        "report",
        "guide",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands))
        .expect("Tauri's build step failed");
}

const ICON: &str = "icons/enviromentat-256.png";
const GOLDEN_FLAT: &str = "../../fixtures/golden/flat.json";
const GOLDEN_FILES: &str = "../../fixtures/golden/startup-files.json";

fn page() {
    // Cargo runs this again only when one of these changes (a folder counts any file in it).
    for path in [
        "ts",
        "tsconfig.json",
        "tsconfig.check.json",
        "package-lock.json",
        ".nvmrc",
        GOLDEN_FLAT,
        GOLDEN_FILES,
        ICON,
    ] {
        println!("cargo:rerun-if-changed={path}");
    }

    // The script behind `node_modules/.bin/tsc`, run with Node found here: run directly,
    // its `#!/usr/bin/env node` line would need Node on the PATH, and when it isn't, the
    // failure would look like tsc's own.
    let tsc = Path::new("node_modules/typescript/bin/tsc");
    if !tsc.exists() {
        panic!(
            "\n\nThe page's TypeScript compiler isn't installed. In crates/gui, run `npm ci` \
             (needs Node {}, from `nvm install`; spec §4).\n\n",
            fs::read_to_string(".nvmrc").unwrap_or_default().trim()
        );
    }

    let node = find_node();
    write_if_changed(Path::new("gen/ts/golden.ts"), golden_module().as_bytes());

    // tsc writes into Cargo's own output folder first; only files that differ are then
    // copied into ui/js. Writing ui/js every time would make it look changed to anything
    // watching it, and the build would never settle.
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("Cargo sets OUT_DIR")).join("page");
    let _ = fs::remove_dir_all(&out); // a stale file from a deleted .ts mustn't survive
    let out_arg = out.to_str().expect("Cargo's output folder is a UTF-8 path");
    run_tsc(&node, tsc, &["-p", "tsconfig.json", "--outDir", out_arg]);
    run_tsc(&node, tsc, &["-p", "tsconfig.check.json"]);
    sync(&out, Path::new("ui/js"));

    // About shows the app's icon, from the one place it's kept.
    let icon = fs::read(ICON).expect("the icon is readable");
    write_if_changed(Path::new("ui/icon.png"), &icon);
}

/// The golden views as a TypeScript module. `as const` keeps every string as its exact
/// value (`"Masked"`, not just any string), so it can be checked against the page's union
/// types; `satisfies` checks it without changing its type, and refuses a field the page's
/// types don't have.
fn golden_module() -> String {
    let read = |path| fs::read_to_string(path).expect("the golden views are readable");
    let (flat, files) = (read(GOLDEN_FLAT), read(GOLDEN_FILES));
    format!(
        "// Made by build.rs from the views in fixtures/golden, for the type check (spec §4).\n\
         // Never edited: it's written again on every build.\n\
         import type {{ FilesView, FlatView }} from \"../../ts/view.js\";\n\n\
         export const flat = {} as const satisfies FlatView;\n\n\
         export const files = {} as const satisfies FilesView;\n",
        flat.trim_end(),
        files.trim_end()
    )
}

/// Node, from nvm's folder or the PATH (`build/node.rs`), or a panic saying where it looked.
fn find_node() -> PathBuf {
    println!("cargo:rerun-if-env-changed=NVM_DIR");
    let nvm_dir = std::env::var_os("NVM_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".nvm")));
    let nvmrc = fs::read_to_string(".nvmrc").ok();
    let path = std::env::var_os("PATH");
    node::find_node(nvm_dir.as_deref(), nvmrc.as_deref(), path.as_deref()).unwrap_or_else(
        |looked| {
            panic!(
                "\n\nCouldn't find Node, which compiles the page's TypeScript (spec §4). \
                 Looked in:\n\n  - {}\n\nInstall it with `nvm install` in crates/gui.\n\n",
                looked.join("\n  - ")
            )
        },
    )
}

fn run_tsc(node: &Path, tsc: &Path, args: &[&str]) {
    let output = Command::new(node)
        .arg(tsc)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("\n\nCouldn't run Node ({}): {error}\n\n", node.display()));
    if !output.status.success() {
        // tsc reports type errors on stdout.
        panic!(
            "\n\nThe page's TypeScript has errors (tsc {}):\n\n{}{}\n",
            args.join(" "),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// Makes `to` hold exactly the `.js` files of `from`, writing only those that differ.
fn sync(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("ui/js can be made");
    let mut made = Vec::new();
    for entry in fs::read_dir(from).expect("tsc's output folder is readable") {
        let path = entry.expect("tsc's output folder is readable").path();
        if path.extension().is_some_and(|e| e == "js") {
            let name = path.file_name().expect("a file has a name").to_owned();
            let bytes = fs::read(&path).expect("tsc's output is readable");
            write_if_changed(&to.join(&name), &bytes);
            made.push(name);
        }
    }
    for entry in fs::read_dir(to).expect("ui/js is readable") {
        let path = entry.expect("ui/js is readable").path();
        let name = path.file_name().expect("a file has a name").to_owned();
        if !made.contains(&name) {
            fs::remove_file(&path).expect("a stale file in ui/js can be removed");
        }
    }
}

fn write_if_changed(path: &Path, bytes: &[u8]) {
    if fs::read(path).ok().as_deref() == Some(bytes) {
        return;
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("the folder can be made");
    }
    fs::write(path, bytes).expect("the file can be written");
}
