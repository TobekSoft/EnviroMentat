//! The facts the status line shows (spec §10), read from this machine.

use std::ffi::OsStr;
use std::path::Path;

use enviromentat_core::model::{Found, SystemInfo};
use enviromentat_core::system::{self, Account};

use crate::startup::Places;

/// The distro, the init system, the account's login shell and the session type.
/// `session_type` is `XDG_SESSION_TYPE` as the caller found it (`x11`, `wayland`,
/// `tty`), passed in so tests never read the real environment. Anything not found is
/// `None`: the status line says "not detected" rather than guessing.
pub fn system_info(places: &Places, session_type: Option<&OsStr>) -> SystemInfo {
    let found = found(&places.root, &places.home);
    let session_type = session_type
        .map(|value| value.to_string_lossy().into_owned())
        .filter(|value| !value.is_empty());

    SystemInfo {
        distro: found.distro,
        init: found.init,
        shell: found.shell,
        session_type,
        // Worked out with the desktop context (M6).
        display_manager: None,
        rules: Some(places.rules.clone()),
    }
}

/// What detection and the status line read (spec §10, §12), from the system under
/// `root`, for the account whose home folder is `home`.
pub(crate) fn found(root: &Path, home: &Path) -> Found {
    let text = |path: &str| {
        std::fs::read(root.join(path))
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    };
    let os_release = text("etc/os-release");
    let value = |key: &str| {
        os_release
            .as_deref()
            .and_then(|text| system::os_release_value(text, key))
    };
    // The name of process 1, the init system ("systemd"), as the kernel reports it.
    let init = text("proc/1/comm")
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());
    let shell = account(root, home).map(|account| account.shell);
    Found {
        distro: value("PRETTY_NAME"),
        id: value("ID"),
        release: value("VERSION_ID"),
        init,
        shell,
    }
}

/// The account whose home folder is `home`, from `/etc/passwd` under `root`. `None` when it
/// isn't there (an account kept on another server, say).
pub(crate) fn account(root: &Path, home: &Path) -> Option<Account> {
    let bytes = std::fs::read(root.join("etc/passwd")).ok()?;
    system::passwd_account_for_home(&String::from_utf8_lossy(&bytes), &home.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{self, Platform};
    use crate::test_support::FakeTree;
    use enviromentat_core::model::{Checked, Rules};

    fn ubuntu() -> Platform {
        platform::built_in()
            .into_iter()
            .find(|p| p.id == "ubuntu")
            .unwrap()
    }

    #[test]
    fn reads_each_fact_from_its_file() {
        let tree = FakeTree::new("system-info");
        tree.write("/etc/os-release", b"PRETTY_NAME=\"Test Linux 1\"\n");
        tree.write("/proc/1/comm", b"systemd\n");
        tree.write(
            "/etc/passwd",
            b"root:x:0:0::/root:/bin/bash\nu:x:1000:1000::/home/u:/bin/zsh\n",
        );
        let places = Places::with_platform(tree.root.clone(), "/home/u".into(), ubuntu());
        let info = system_info(&places, Some(OsStr::new("wayland")));
        assert_eq!(info.distro.as_deref(), Some("Test Linux 1"));
        assert_eq!(info.init.as_deref(), Some("systemd"));
        assert_eq!(info.shell.as_deref(), Some("/bin/zsh"));
        assert_eq!(info.session_type.as_deref(), Some("wayland"));
    }

    #[test]
    fn missing_files_mean_not_detected() {
        let tree = FakeTree::new("system-info-empty");
        let places = Places::with_platform(tree.root.clone(), "/home/u".into(), ubuntu());
        let info = system_info(&places, None);
        // Only the rules, which the test gave: no release was found, so not checked.
        assert_eq!(
            info,
            SystemInfo {
                rules: Some(Rules {
                    platform: "Ubuntu".to_string(),
                    release: None,
                    checked: Checked::NotChecked,
                }),
                ..SystemInfo::default()
            }
        );
    }
}
