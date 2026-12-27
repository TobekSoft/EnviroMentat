//! The collector on Linux Mint 22.3's stock startup files (`fixtures/linuxmint/tree`, made by
//! `fixtures/linuxmint/fetch.sh` from Mint's and Ubuntu's packages; spec §13). What these files
//! hold is real, so each check here is one a made-up tree couldn't give: that the app finds what
//! a stock Mint desktop has, and reads it the way its readers do.

use std::path::PathBuf;

use enviromentat_collect_local::startup::{self, Group, Places};
use enviromentat_collect_local::system::system_info;
use enviromentat_core::RawText;
use enviromentat_core::model::{Checked, Note, Role};
use enviromentat_core::startup::stack::{self, Shell};

/// The fake root, and the made-up account's home folder in it.
fn places() -> Places {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/linuxmint/tree");
    Places::fake(root, PathBuf::from("/home/u")).expect("detected as a known distro")
}

/// The paths of a group's files, in the order its reader reads them.
fn paths(group: &Group) -> Vec<String> {
    group
        .files
        .iter()
        .map(|file| file.path.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn login_shell_reads_mints_profile_d_and_only_sh_files() {
    let group = startup::login_shell(&places());
    // `vte.csh` is in the folder but isn't `*.sh`, so bash never reads it. A new account has
    // `~/.profile` from /etc/skel and neither of the files bash would read before it.
    assert_eq!(
        paths(&group),
        [
            "/etc/profile",
            "/etc/profile.d/01-locale-fix.sh",
            "/etc/profile.d/bash_completion.sh",
            "/etc/profile.d/flatpak.sh",
            "/etc/profile.d/im-config_wayland.sh",
            "/etc/profile.d/vte-2.91.sh",
            "/home/u/.profile",
        ]
    );
}

#[test]
fn pam_finds_its_files_and_follows_the_locale_link_inside_the_tree() {
    let group = startup::pam(&places());
    assert_eq!(
        paths(&group),
        [
            "/etc/security/pam_env.conf",
            "/etc/environment",
            "/etc/default/locale",
        ]
    );
    // /etc/default/locale is a link to ../locale.conf: one line, read from the tree.
    assert_eq!(group.files[2].parsed.statements.len(), 1);
}

#[test]
fn environment_d_reads_the_accessibility_files_and_notes_flatpaks_generator() {
    let group = startup::environment_d(&places());
    assert_eq!(
        paths(&group),
        [
            "/etc/environment.d/90atk-adaptor.conf",
            "/etc/environment.d/90qt-a11y.conf",
            "/usr/lib/environment.d/99-environment.conf",
        ]
    );
    // Flatpak's generator is a program whose output no file shows; systemd's own isn't noted.
    let programs: Vec<String> = group
        .notes
        .iter()
        .filter_map(|note| match note {
            Note::RunsPrograms { program } => {
                Some(String::from_utf8_lossy(program.as_bytes()).into_owned())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        programs,
        ["/usr/lib/systemd/user-environment-generators/60-flatpak"]
    );
}

/// Spec §12: the tree is detected as Linux Mint, by its own manifest, checked for 22.3.
#[test]
fn detected_as_its_own_distro_with_its_release_checked() {
    let places = places();
    assert_eq!(places.platform.id, "linuxmint");
    assert_eq!(places.rules.platform, "Linux Mint");
    assert_eq!(places.rules.release.as_deref(), Some("22.3"));
    assert_eq!(places.rules.checked, Checked::RealMachine);
}

#[test]
fn status_line_facts_are_detected() {
    let info = system_info(&places(), None);
    let distro = info.distro.unwrap_or_default();
    // /etc/os-release is a link to ../usr/lib/os-release, from Mint's own base-files.
    assert!(distro.starts_with("Linux Mint 22.3"), "distro: {distro}");
    assert_eq!(info.init.as_deref(), Some("systemd"));
    assert_eq!(info.shell.as_deref(), Some("/bin/bash"));
}

/// Spec §5 (2026-12-14): stock `~/.profile` adds `~/bin` at line 21 and `~/.local/bin` in
/// front of that at line 26. Line 26 builds on line 21, so line 21's part is still in the
/// value: it is kept, not overridden.
#[test]
fn a_line_that_a_later_line_adds_to_is_kept_not_overridden() {
    let places = places();
    let group = startup::login_shell(&places);
    let vars = stack::assemble(
        &group.files,
        &startup::inherited(&places),
        Shell::Interactive,
    );
    let path = vars
        .iter()
        .find(|var| var.name.to_string_lossy() == "PATH")
        .expect("PATH is set");
    // Each layer's line in `~/.profile` with its role, in reading order.
    let roles: Vec<(Option<u32>, Role)> = (0..path.layers.len())
        .filter(|&index| {
            path.layers[index]
                .location
                .as_ref()
                .is_some_and(|at| at.file.to_string_lossy() == "/home/u/.profile")
        })
        .map(|index| {
            let line = path.layers[index].location.as_ref().and_then(|at| at.line);
            (line, path.role(index))
        })
        .collect();
    assert_eq!(
        roles,
        [(Some(21), Role::AddedTo), (Some(26), Role::Decides)]
    );
}

#[test]
fn a_folder_check_for_a_folder_that_isnt_there_skips_its_line() {
    // Stock `~/.profile` adds `~/bin` and `~/.local/bin` to PATH only if each folder exists,
    // and the made-up account has neither (spec §7.2, Folder checks).
    let places = places();
    let group = startup::login_shell(&places);
    let folders = |path: &RawText| places.on_disk(path);
    let vars = stack::assemble_beside(
        &group.files,
        &startup::inherited(&places),
        &stack::Elsewhere::new(),
        Shell::Interactive,
        Some(&folders),
    );
    let path = vars
        .iter()
        .find(|var| var.name.to_string_lossy() == "PATH")
        .expect("PATH is set");
    let in_profile: Vec<_> = path
        .layers
        .iter()
        .filter(|layer| {
            layer
                .location
                .as_ref()
                .is_some_and(|at| at.file.to_string_lossy() == "/home/u/.profile")
        })
        .collect();
    assert_eq!(in_profile.len(), 2, "{in_profile:?}");
    for layer in &in_profile {
        assert!(layer.skipped.is_some(), "not skipped: {layer:?}");
    }
    // What the skipped lines would have added isn't in the value, so it gets no ✗. Here no
    // other line sets PATH, so it is the login's alone: no value from the files at all.
    if let Some(value) = path.resolved() {
        let value = value.to_string_lossy();
        assert!(!value.contains("/home/u/bin"), "{value}");
        assert!(!value.contains("/home/u/.local/bin"), "{value}");
    }
}
