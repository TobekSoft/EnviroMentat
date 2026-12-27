//! The flat view on Linux Mint 22.3's stock startup files (`fixtures/linuxmint/tree`, spec
//! §13): what a new account on a stock Mint desktop would be shown.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use enviromentat_collect_local::startup::Places;
use enviromentat_core::model::{Context, Host, Source, UserMode};
use enviromentat_view::{Part, Reveal, SetBy, Value, files, flat};

fn view() -> flat::FlatView {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/linuxmint/tree");
    let places = Places::fake(root, PathBuf::from("/home/u")).expect("detected as Linux Mint");
    let request = flat::Request {
        context: Context {
            host: Host::Local,
            user: UserMode::Current,
            source: Source::Terminal,
        },
        reveal: Reveal::None,
        filter: None,
    };
    flat::flat(&places, Some(OsStr::new("x11")), &request).unwrap()
}

#[test]
fn the_count_says_what_wasnt_checked() {
    // Five files bash reads whose paths are known only when it runs (spec §10, What wasn't
    // checked): `/etc/profile.d/bash_completion.sh`'s
    // `${XDG_CONFIG_HOME:-$HOME/.config}/bash_completion`; bash-completion's `"$compat_dir"/*`
    // and `$user_completion`, reached two ways, each counted once; and two that
    // `/etc/profile.d/im-config_wayland.sh` reaches through the desktop login's
    // `70im-config_launch` (in the fixtures since 2026-12-26; this was three without it).
    let view = view();
    assert_eq!(
        view.status.problems,
        "No problems found · 5 files not checked"
    );
    // They are listed there, and the files that are read are in By place: nothing in the
    // stock files is left for Worth knowing.
    assert_eq!(view.notes, []);
}

#[test]
fn a_file_reached_two_ways_is_listed_once_with_both() {
    let view = view();
    let entries: Vec<(&str, Vec<&str>)> = view
        .files_not_checked
        .iter()
        .map(|entry| {
            let ways = entry.reached.iter().map(String::as_str).collect();
            (entry.file.words.as_str(), ways)
        })
        .collect();
    let completion = "/usr/share/bash-completion/bash_completion";
    assert_eq!(
        entries[2],
        (
            "$user_completion: its path is known only when bash runs",
            vec![
                format!("/etc/profile.d/bash_completion.sh:12 → {completion}:2281").as_str(),
                format!("~/.profile:15 → ~/.bashrc:113 → {completion}:2281").as_str(),
            ]
        )
    );
}

/// A row's value as the table shows it, the unknown parts as `‹…›`.
fn in_words(value: &Value) -> String {
    let Value::Set { parts, .. } = value else {
        return format!("{value:?}");
    };
    parts
        .iter()
        .map(|part| match part {
            Part::Known(text) => text.to_string_lossy().into_owned(),
            Part::Unknown(unknown) => format!("‹{}›", unknown.words),
        })
        .collect()
}

#[test]
fn what_the_login_sets_has_rows() {
    // Spec §10 (2026-12-25). `MAIL` has none: not every login sets it.
    let view = view();
    let from_login: Vec<(String, String)> = view
        .rows
        .iter()
        .filter(|row| row.set_by.fact == SetBy::Login)
        .map(|row| {
            assert_eq!(row.set_by.words, "the login");
            // The login isn't a line, so no line sets it.
            assert_eq!((row.times_set, &row.more_lines), (0, &None));
            let name = row.name.to_string_lossy().into_owned();
            (name, in_words(&row.setting.value))
        })
        .collect();
    let expected = [
        ("HOME", "/home/u"),
        ("LOGNAME", "u"),
        ("SHELL", "/bin/bash"),
        ("USER", "u"),
    ]
    .map(|(name, value)| (name.to_string(), value.to_string()));
    assert_eq!(from_login, expected);
}

#[test]
fn path_keeps_its_row_when_no_line_that_sets_it_runs() {
    // A new account has neither `~/bin` nor `~/.local/bin`, so `~/.profile` skips both its
    // lines: the login's value stands, and the stack shows the skipped lines after it.
    let view = view();
    let path = view
        .rows
        .iter()
        .find(|row| row.name.as_bytes() == b"PATH")
        .expect("PATH has a row");
    let stack: Vec<(&str, &str, bool)> = path
        .stack
        .iter()
        .map(|layer| {
            let read = !matches!(layer.role.fact, enviromentat_core::model::Role::NotRead(_));
            let at = layer.at.as_ref().unwrap().words.as_str();
            (at, layer.does.words.as_str(), read)
        })
        .collect();
    assert_eq!(
        stack,
        [
            (
                "/etc/environment:1",
                "sets it to `/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/usr/games:/usr/local/games:/snap/bin`",
                true
            ),
            ("~/.profile:21", "adds `~/bin` in front", false),
            ("~/.profile:26", "adds `~/.local/bin` in front", false)
        ]
    );
}

#[test]
fn path_lists_the_logins_own_folders() {
    // Spec §10, The whole of `PATH`: they come from `/etc/environment`, not one `$PATH`.
    let view = view();
    let path = view
        .rows
        .iter()
        .find(|row| row.name.as_bytes() == b"PATH")
        .expect("PATH has a row");
    let entries = path.entries.as_ref().expect("a list");
    let shown: Vec<&str> = entries.iter().map(|entry| entry.shown.as_str()).collect();
    assert_eq!(
        shown,
        [
            "/usr/local/sbin",
            "/usr/local/bin",
            "/usr/sbin",
            "/usr/bin",
            "/sbin",
            "/bin",
            "/usr/games",
            "/usr/local/games",
            "/snap/bin",
        ]
    );
    for entry in entries {
        assert_eq!(entry.added_by.as_ref().unwrap().words, "/etc/environment:1");
        assert!(entry.on_disk.is_some() && entry.unknown.is_none());
    }
    assert_eq!((path.times_set, &path.more_lines), (1, &None));
    assert_eq!(path.setting.doubts, []);
}

/// Spec §7.4: a server's CLI prints its views, and the window reads them back.
#[test]
fn views_come_back_from_json_as_they_were() {
    for distro in ["linuxmint", "ubuntu", "golden"] {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(distro)
            .join("tree");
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
        let json = serde_json::to_vec(&view).unwrap();
        let back: flat::FlatView = serde_json::from_slice(&json).unwrap();
        assert!(back == view, "{distro}: the flat view changed");

        let view = files::startup_files(&places, &Reveal::None);
        let json = serde_json::to_vec(&view).unwrap();
        let back: files::FilesView = serde_json::from_slice(&json).unwrap();
        assert!(back == view, "{distro}: the startup-files view changed");
    }
}
