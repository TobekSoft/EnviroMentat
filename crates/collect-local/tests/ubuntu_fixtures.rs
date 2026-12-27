//! The collector on Ubuntu 24.04's stock startup files (`fixtures/ubuntu/tree`, made by
//! `fixtures/ubuntu/fetch.sh` from Ubuntu's packages; spec §13). What these files hold is
//! real, so each check here is one a made-up tree couldn't give: that the app finds what a
//! stock Ubuntu server has, and reads it the way its readers do.

use std::path::PathBuf;

use enviromentat_collect_local::startup::{self, Group, Places};
use enviromentat_collect_local::system::system_info;
use enviromentat_core::RawText;
use enviromentat_core::lists::{self, Duplicate};
use enviromentat_core::model::{Checked, Doubt, Location, Note, Sourced};
use enviromentat_core::startup::Statement;
use enviromentat_core::startup::stack::{self, Shell};

/// The fake root, and the made-up account's home folder in it.
fn places() -> Places {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ubuntu/tree");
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
fn login_shell_reads_profile_d_in_byte_order_and_only_sh_files() {
    let group = startup::login_shell(&places());
    // Capitals sort first by bytes, as the app sorts (spec §7.1). `gawk.csh` is in the
    // folder but isn't `*.sh`, so bash never reads it. A new account has `~/.profile` from
    // /etc/skel and neither of the files bash would read before it.
    assert_eq!(
        paths(&group),
        [
            "/etc/profile",
            "/etc/profile.d/01-locale-fix.sh",
            "/etc/profile.d/Z97-byobu.sh",
            "/etc/profile.d/Z99-cloud-locale-test.sh",
            "/etc/profile.d/Z99-cloudinit-warnings.sh",
            "/etc/profile.d/apps-bin-path.sh",
            "/etc/profile.d/bash_completion.sh",
            "/etc/profile.d/gawk.sh",
            "/home/u/.profile",
        ]
    );
}

/// Spec §7.2 (2026-12-13): bash-completion is followed. Its functions run only where
/// called, so it gives no layers; what it does show is the two files it reads whose paths
/// are known only when it runs, `/etc/bash_completion.d/*` and `~/.bash_completion`.
#[test]
fn bash_completion_is_followed_and_shows_the_files_it_reads() {
    let group = startup::login_shell(&places());
    let file = group
        .files
        .iter()
        .find(|file| file.path.to_string_lossy() == "/etc/profile.d/bash_completion.sh")
        .expect("bash_completion.sh is read");
    let source = file
        .sources
        .iter()
        .find(|source| {
            source.path.to_string_lossy() == "/usr/share/bash-completion/bash_completion"
        })
        .expect("bash_completion.sh reads bash-completion");
    assert_eq!(source.outcome, Sourced::Followed);
    let followed = source.file.as_ref().expect("followed, so read");
    let unknown: Vec<(u32, Sourced)> = followed
        .sources
        .iter()
        .map(|s| (s.line, s.outcome))
        .collect();
    assert_eq!(
        unknown,
        [(2273, Sourced::PathNotKnown), (2281, Sourced::PathNotKnown)]
    );
    let sets_something = followed.parsed.statements.iter().any(|s| {
        matches!(
            s,
            Statement::Assign { exported: true, .. } | Statement::Export { .. }
        )
    });
    assert!(!sets_something);
}

/// Spec §7.1 and §7.2 (2026-12-13): byobu reads `~/.profile` in five branches of one
/// chain, at most one of which runs, and `apps-bin-path.sh` adds `/snap/bin` after `PATH`
/// where `~/.profile` adds before it. Read one after another, `~/bin` came six times and
/// the app called the language order a likely mistake.
#[test]
fn byobus_branches_are_alternatives_and_its_path_order_changes_nothing() {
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
    let by_language = path.layers.iter().any(|layer| {
        layer
            .doubts
            .iter()
            .any(|doubt| matches!(doubt, Doubt::OrderByLanguage(_)))
    });
    assert!(!by_language);
    // Twice, not six times: once as if byobu's last branch ran (which one runs isn't
    // known), once from `~/.profile` itself.
    let winner = path.resolved().expect("PATH has a value").to_string_lossy();
    assert_eq!(winner.matches("/home/u/bin:").count(), 2, "{winner}");
}

/// The duplicates of `name` in the variables a group gives, with what the tree says.
fn duplicates_in(group: &Group, places: &Places, name: &str) -> Vec<(String, Duplicate)> {
    let vars = stack::assemble(
        &group.files,
        &startup::inherited(places),
        Shell::Interactive,
    );
    let var = vars
        .iter()
        .find(|var| var.name.to_string_lossy() == name)
        .unwrap_or_else(|| panic!("{name} is set"));
    let entries = lists::entries(var).expect("a list with a value");
    let home = places.home.as_os_str().as_encoded_bytes();
    lists::duplicates(var, &entries, home)
        .into_iter()
        .map(|(entry, duplicate)| (entry.to_string_lossy().into_owned(), duplicate))
        .collect()
}

/// Spec §10 (2026-12-13): stock Ubuntu's duplicates aren't counted. The terminal's come
/// from `~/.profile` read inside byobu's branch, which may not run; the user manager's
/// `/snap/bin` from `/etc/environment` and snapd's own file.
#[test]
fn stock_duplicates_are_marked_but_not_counted() {
    let places = places();
    let byobu = |line| {
        Duplicate::IfRuns(Location {
            file: RawText::from("/etc/profile.d/Z97-byobu.sh"),
            line: Some(line),
        })
    };
    let terminal = duplicates_in(&startup::login_shell(&places), &places, "PATH");
    // byobu's five branches are walked in reading order (spec §5): `~/bin` keeps the first
    // branch that added it, `~/.local/bin` the last. Either way true: if that line runs,
    // the entry is there twice.
    assert_eq!(
        terminal,
        [
            ("/home/u/.local/bin".to_string(), byobu(37)),
            ("/home/u/bin".to_string(), byobu(27)),
        ]
    );
    let user_manager = duplicates_in(&startup::environment_d(&places), &places, "PATH");
    assert_eq!(
        user_manager,
        [("/snap/bin".to_string(), Duplicate::FromTheSystem)]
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
fn environment_d_reads_snapd_and_the_link_to_etc_environment() {
    let group = startup::environment_d(&places());
    assert_eq!(
        paths(&group),
        [
            "/etc/environment.d/90qt-a11y.conf",
            "/usr/lib/environment.d/99-environment.conf",
            "/usr/lib/environment.d/990-snapd.conf",
        ]
    );
    // The link points to /etc/environment, absolute: read from the tree's copy.
    assert_eq!(group.files[1].parsed.statements.len(), 1);
    // systemd's own generator is the environment.d reader, not a program to note.
    assert!(
        !group
            .notes
            .iter()
            .any(|note| matches!(note, Note::RunsPrograms { .. })),
        "notes: {:?}",
        group.notes
    );
}

/// Spec §12: the tree is detected as Ubuntu, by its own manifest, checked for 24.04.
#[test]
fn detected_as_its_own_distro_with_its_release_checked() {
    let places = places();
    assert_eq!(places.platform.id, "ubuntu");
    assert_eq!(places.rules.platform, "Ubuntu");
    assert_eq!(places.rules.release.as_deref(), Some("24.04"));
    assert_eq!(places.rules.checked, Checked::RealMachine);
}

#[test]
fn status_line_facts_are_detected() {
    let info = system_info(&places(), None);
    let distro = info.distro.unwrap_or_default();
    // /etc/os-release is a link to ../usr/lib/os-release, as Ubuntu ships it.
    assert!(distro.starts_with("Ubuntu 24.04"), "distro: {distro}");
    assert_eq!(info.init.as_deref(), Some("systemd"));
    assert_eq!(info.shell.as_deref(), Some("/bin/bash"));
}
