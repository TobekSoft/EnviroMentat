//! On made-up home folders only (spec §14, M5b).

use super::*;
use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;
use std::process::Command;

use enviromentat_core::path_folders::LOAD;

const LIST: &str = "/home/u/.config/enviromentat/path.sh";
const PROFILE: &str = "/home/u/.profile";
const COPY: &str = "/home/u/.profile.before-enviromentat";

/// Mint's stock account in a folder of its own, deleted when dropped.
struct Home {
    root: PathBuf,
}

impl Home {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("enviromentat-path-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/linuxmint/tree");
        copy_tree(&from, &root);
        let home = Home { root };
        for folder in ["/home/u/tools/bin", "/home/u/apps/bin", "/opt/x"] {
            fs::create_dir_all(home.path(folder)).unwrap();
        }
        home
    }

    fn places(&self) -> Places {
        Places::fake(self.root.clone(), PathBuf::from("/home/u")).expect("detected as Mint")
    }

    fn path(&self, path: &str) -> PathBuf {
        self.root.join(path.trim_start_matches('/'))
    }

    fn text(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap()
    }

    fn write(&self, path: &str, text: &str) {
        let real = self.path(path);
        fs::create_dir_all(real.parent().unwrap()).unwrap();
        fs::write(real, text).unwrap();
    }

    fn add(&self, folder: &str) -> Result<(), WhyNot> {
        apply(&self.places(), &Edit::Add(folder.into()))
    }

    fn folders(&self) -> Vec<RawText> {
        current(&self.places()).unwrap().folders
    }

    /// Every file under the home folder, with its text: to see that nothing changed.
    fn everything(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut found = Vec::new();
        let mut look_in = vec![self.path("/home/u")];
        while let Some(folder) = look_in.pop() {
            for entry in fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() && !path.is_symlink() {
                    look_in.push(path);
                } else {
                    let text = fs::read(&path).unwrap_or_default();
                    found.push((path, text));
                }
            }
        }
        found.sort();
        found
    }

    /// `PATH` after `shell` reads `~/.profile`, from an empty environment.
    fn path_in(&self, shell: &str) -> String {
        let output = Command::new(shell)
            .args(["-c", ". \"$HOME/.profile\"; printf %s \"$PATH\""])
            .env_clear()
            .env("HOME", self.path("/home/u"))
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let home = self.path("/home/u").to_string_lossy().into_owned();
        String::from_utf8(output.stdout)
            .unwrap()
            .replace(&home, "~")
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::set_permissions(self.path("/home/u"), fs::Permissions::from_mode(0o755));
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        if path.is_symlink() {
            symlink(fs::read_link(&path).unwrap(), target).unwrap();
        } else if path.is_dir() {
            copy_tree(&path, &target);
        } else {
            fs::copy(&path, target).unwrap();
        }
    }
}

#[test]
fn the_first_folder_changes_profile_once_and_keeps_a_copy() {
    let home = Home::new("first");
    let stock = home.text(PROFILE);
    fs::set_permissions(home.path(PROFILE), fs::Permissions::from_mode(0o640)).unwrap();

    let plan = plan(&home.places(), &Edit::Add("/home/u/tools/bin".into())).unwrap();
    let first = plan.first.unwrap();
    assert_eq!(
        (first.profile, first.copy, first.also),
        (PROFILE.into(), COPY.into(), vec![])
    );
    // A plan writes nothing.
    assert!(!home.path(LIST).exists() && home.text(PROFILE) == stock);

    home.add("/home/u/tools/bin").unwrap();
    assert_eq!(home.text(PROFILE), format!("{stock}{LOAD}\n"));
    assert_eq!(home.text(COPY), stock);
    for file in [PROFILE, COPY] {
        let mode = fs::metadata(home.path(file)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640, "{file}");
    }

    home.add("/home/u/apps/bin").unwrap();
    assert_eq!(home.text(PROFILE), format!("{stock}{LOAD}\n"));
    assert!(!home.path(&format!("{COPY}-2")).exists());
    // The home folder and the app's: nothing left over from writing.
    let left: Vec<_> = home
        .everything()
        .into_iter()
        .filter(|(path, _)| path.to_string_lossy().contains("-new"))
        .collect();
    assert_eq!(left, []);
}

#[test]
fn sh_and_bash_search_them_in_the_order_shown() {
    let home = Home::new("shells");
    for folder in ["/opt/x", "/home/u/apps/bin", "/home/u/tools/bin"] {
        home.add(folder).unwrap();
    }
    let places = home.places();
    let edit = Edit::Move {
        folder: "/home/u/tools/bin".into(),
        earlier: false,
    };
    apply(&places, &edit).unwrap();
    let shown = ["/home/u/apps/bin", "/home/u/tools/bin", "/opt/x"].map(RawText::from);
    assert_eq!(home.folders(), shown);
    for shell in ["/bin/sh", "/bin/bash"] {
        assert_eq!(
            home.path_in(shell),
            "~/apps/bin:~/tools/bin:/opt/x:/usr/bin:/bin",
            "{shell}"
        );
    }
}

#[test]
fn removing_the_last_leaves_a_login_that_works() {
    let home = Home::new("remove");
    home.add("/opt/x").unwrap();
    apply(&home.places(), &Edit::Remove("/opt/x".into())).unwrap();
    assert_eq!(home.folders(), []);
    assert!(home.path("/opt/x").is_dir(), "the folder itself stays");
    assert_eq!(home.path_in("/bin/sh"), "/usr/bin:/bin");
    // With the app's file gone altogether too.
    fs::remove_file(home.path(LIST)).unwrap();
    assert_eq!(home.path_in("/bin/sh"), "/usr/bin:/bin");
}

#[test]
fn a_folder_can_be_changed_for_another() {
    let home = Home::new("change");
    home.add("/opt/x").unwrap();
    let change = |from: &str, to: &str| {
        let edit = Edit::Change {
            from: from.into(),
            to: to.into(),
        };
        apply(&home.places(), &edit)
    };
    change("/opt/x", "/home/u/tools/bin").unwrap();
    assert_eq!(home.folders(), ["/home/u/tools/bin".into()]);
    // The window showed a list that has changed since.
    assert_eq!(change("/opt/x", "/home/u/apps/bin"), Err(WhyNot::Gone));
}

#[test]
fn a_folder_that_cant_or_neednt_be_added_is_refused() {
    let home = Home::new("folder");
    fs::create_dir_all(home.path("/opt/a:b")).unwrap();
    home.write("/opt/file", "");
    let before = home.everything();
    let refused = |folder: &str| home.add(folder).unwrap_err();
    assert!(matches!(refused("tools"), WhyNot::Folder(_)));
    assert!(matches!(refused("/opt/a:b"), WhyNot::Folder(_)));
    assert!(matches!(refused("/opt/a\nb"), WhyNot::Folder(_)));
    assert_eq!(refused("/opt/none"), WhyNot::NoSuchFolder);
    assert_eq!(refused("/opt/file"), WhyNot::NotAFolder);
    // The stock `~/.profile` adds it once it's there...
    assert!(matches!(
        refused("/home/u/.local/bin"),
        WhyNot::ComesByItself(_)
    ));
    // ...and has it from then on.
    fs::create_dir_all(home.path("/home/u/.local/bin")).unwrap();
    assert!(matches!(
        refused("/home/u/.local/bin"),
        WhyNot::InPathAlready(_)
    ));
    assert_eq!(home.everything(), before);
    home.add("/opt/x").unwrap();
    assert_eq!(home.add("/opt/x"), Err(WhyNot::AddedAlready));
}

#[test]
fn a_folder_every_account_can_write_to_is_noticed() {
    let home = Home::new("others");
    let open = |mode| {
        fs::set_permissions(home.path("/opt/x"), fs::Permissions::from_mode(mode)).unwrap();
        plan(&home.places(), &Edit::Add("/opt/x".into()))
            .unwrap()
            .others_can_write
    };
    assert!(open(0o777));
    assert!(!open(0o775));
}

/// Each setup the app doesn't write to: made by `set_up`, refused as `expected`, with
/// nothing changed.
fn refuses(name: &str, set_up: impl Fn(&Home), expected: WhyNot) {
    let home = Home::new(name);
    set_up(&home);
    let before = home.everything();
    assert_eq!(home.add("/opt/x"), Err(expected), "{name}");
    assert_eq!(home.everything(), before, "{name}");
}

#[test]
fn an_unusual_setup_is_left_alone() {
    refuses(
        "no-profile",
        |home| fs::remove_file(home.path(PROFILE)).unwrap(),
        WhyNot::NoProfile,
    );
    refuses(
        "link",
        |home| {
            fs::rename(home.path(PROFILE), home.path("/home/u/kept")).unwrap();
            symlink("kept", home.path(PROFILE)).unwrap();
        },
        WhyNot::IsALink(PROFILE.into()),
    );
    refuses(
        "read-only",
        |home| {
            let mode = fs::Permissions::from_mode(0o444);
            fs::set_permissions(home.path(PROFILE), mode).unwrap();
        },
        WhyNot::NotWritable(PROFILE.into()),
    );
    refuses(
        "mistake",
        |home| home.write(PROFILE, "if true; then\n"),
        WhyNot::ProfileHasMistake,
    );
    refuses(
        "stops",
        |home| home.write(PROFILE, "[ -d /x ] && return\n"),
        WhyNot::ProfileMayStop,
    );
    refuses(
        "instead",
        |home| home.write("/home/u/.bash_profile", "export A=1\n"),
        WhyNot::ReadsInstead("/home/u/.bash_profile".into()),
    );
    refuses(
        "edited",
        |home| home.write(LIST, "export PATH=\"/mine:$PATH\"\n"),
        WhyNot::EditedByHand,
    );
    refuses(
        "list-link",
        |home| {
            home.write("/home/u/kept", "");
            fs::create_dir_all(home.path(LIST).parent().unwrap()).unwrap();
            symlink("/home/u/kept", home.path(LIST)).unwrap();
        },
        WhyNot::IsALink(LIST.into()),
    );
}

#[test]
fn a_change_that_fails_halfway_is_undone() {
    let home = Home::new("halfway");
    // The app's folder can be written to, the home folder can't: the list is written, and
    // then `~/.profile` can't be.
    fs::create_dir_all(home.path(LIST).parent().unwrap()).unwrap();
    let before = home.everything();
    let lock = |mode| {
        fs::set_permissions(home.path("/home/u"), fs::Permissions::from_mode(mode)).unwrap();
    };
    lock(0o555);
    let result = home.add("/opt/x");
    lock(0o755);
    assert!(matches!(result, Err(WhyNot::Failed(_))), "{result:?}");
    assert_eq!(home.everything(), before);
}

#[test]
fn a_file_changed_in_between_is_not_written_over() {
    let home = Home::new("between");
    let places = home.places();
    let read = files::read(&places, Path::new(PROFILE)).unwrap();
    home.write(PROFILE, "export MINE=1\n");
    assert_eq!(
        files::replace(&read, b"export OURS=1\n"),
        Err(WhyNot::ChangedMeanwhile)
    );
    assert_eq!(home.text(PROFILE), "export MINE=1\n");
    // One that has turned up since counts too.
    let missing = files::read(&places, Path::new(LIST)).unwrap();
    home.write(LIST, "mine\n");
    assert_eq!(
        files::replace(&missing, b"ours\n"),
        Err(WhyNot::ChangedMeanwhile)
    );
    assert_eq!(home.text(LIST), "mine\n");
}

#[test]
fn an_earlier_copy_is_never_written_over() {
    let home = Home::new("copy");
    home.write(COPY, "an earlier one\n");
    home.add("/opt/x").unwrap();
    assert_eq!(home.text(COPY), "an earlier one\n");
    assert!(home.path(&format!("{COPY}-2")).exists());
}

#[test]
fn folders_kept_from_before_come_back_and_the_plan_says_so() {
    let home = Home::new("before");
    let stock = home.text(PROFILE);
    home.add("/opt/x").unwrap();
    // Someone puts `~/.profile` back as it was; the list is still there.
    home.write(PROFILE, &stock);
    let plan = |folder: &str| plan(&home.places(), &Edit::Add(folder.into())).unwrap();
    let new = plan("/home/u/tools/bin");
    assert_eq!(new.first.unwrap().also, ["/opt/x".into()]);
    assert_eq!(
        new.folders,
        ["/home/u/tools/bin", "/opt/x"].map(RawText::from)
    );
    // Adding the one that was kept brings it back, once.
    let same = plan("/opt/x");
    assert_eq!(same.first.unwrap().also, []);
    assert_eq!(same.folders, ["/opt/x".into()]);
}
