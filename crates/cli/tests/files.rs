//! Runs the built `enviromentat files` on a fake file tree (`--root`), so no test
//! reads the real machine's startup files (spec §13).

use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// A fake system in the temp folder, removed when dropped.
struct Tree(PathBuf);

impl Tree {
    /// A made-up system that detection reads as Ubuntu 24.04 (spec §12).
    fn new(name: &str) -> Self {
        let tree = Tree::bare(name);
        tree.write("/etc/os-release", "ID=ubuntu\nVERSION_ID=\"24.04\"\n");
        tree.write("/proc/1/comm", "systemd\n");
        tree.write("/etc/passwd", "u:x:1000:1000::/home/u:/bin/bash\n");
        tree
    }

    /// An empty folder: nothing for detection to find.
    fn bare(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "enviromentat-cli-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Tree(root)
    }

    fn write(&self, path: &str, content: &str) {
        let real = self.0.join(path.trim_start_matches('/'));
        fs::create_dir_all(real.parent().unwrap()).unwrap();
        fs::write(real, content).unwrap();
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(tree: &Tree, command: &[&str], extra: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_enviromentat"))
        .args(command)
        .arg("--root")
        .arg(&tree.0)
        .args(["--home", "/home/u"])
        .args(extra)
        .env_clear()
        .output()
        .unwrap()
}

fn files(tree: &Tree, extra: &[&str]) -> String {
    let output = run(tree, &["files"], extra);
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// Spec §12: no manifest fits, so nothing is read; the reason and what was found are
/// printed instead, and the exit code is 3, for `files` and `show --terminal` alike.
#[test]
fn a_system_no_manifest_fits_is_not_supported() {
    let tree = Tree::bare("not-supported");
    tree.write(
        "/etc/os-release",
        "PRETTY_NAME=\"Fedora Linux 43\"\nID=fedora\n",
    );
    tree.write("/etc/profile", "export EDITOR=vim\n");
    for command in [&["files"][..], &["show", "--terminal"][..]] {
        let output = run(&tree, command, &[]);
        assert_eq!(output.status.code(), Some(3), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.starts_with("Not supported here:"), "{text}");
        assert!(
            text.contains("Found: Fedora Linux 43 (ID fedora)"),
            "{text}"
        );
        assert!(!text.contains("EDITOR"), "{text}");
    }
    let output = run(&tree, &["files"], &["--json"]);
    assert_eq!(output.status.code(), Some(3));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["view"], "not-supported");
    assert_eq!(json["fact"]["found"]["id"], "fedora");
}

#[test]
fn lists_each_group_with_what_files_set() {
    let tree = Tree::new("groups");
    tree.write("/etc/profile", "export PATH=/usr/bin:/bin\n");
    tree.write("/home/u/.profile", "export PATH=\"$HOME/bin:$PATH\"\n");
    tree.write("/etc/environment", "LANG=C\n");
    tree.write("/etc/environment.d/50-a.conf", "GH_TOKEN=fixture-secret\n");
    let text = files(&tree, &[]);
    assert!(text.contains("Login shell (bash -l)"), "{text}");
    assert!(
        text.contains("  /etc/profile  [System]\n    line 1: PATH=/usr/bin:/bin\n"),
        "{text}"
    );
    assert!(
        // Built from an exact line, so exact too.
        text.contains("    line 1: PATH=/home/u/bin:/usr/bin:/bin\n"),
        "{text}"
    );
    assert!(
        text.contains("  /etc/environment  [System]\n    line 1: LANG=C\n"),
        "{text}"
    );
    assert!(text.contains("GH_TOKEN=••••••••"), "{text}");
    assert!(!text.contains("fixture-secret"), "{text}");
}

#[test]
fn a_plain_path_assignment_counts() {
    // Ubuntu's default ~/.profile assigns PATH without `export`: it is still a layer,
    // since the login put PATH in the environment.
    let tree = Tree::new("inherited");
    tree.write(
        "/home/u/.profile",
        "if [ -d \"$HOME/bin\" ] ; then\n    PATH=\"$HOME/bin:$PATH\"\nfi\nLOCAL_ONLY=1\n",
    );
    // The folder is there, so the line runs (spec §7.2, Folder checks).
    tree.write("/home/u/bin/tool", "");
    let text = files(&tree, &[]);
    assert!(
        text.contains(
            "    line 2: PATH=/home/u/bin:$PATH  \
             (partly known: `$PATH` comes from the login)\n"
        ),
        "{text}"
    );
    assert!(!text.contains("LOCAL_ONLY"), "{text}");
}

#[test]
fn a_line_inside_a_folder_check_for_a_folder_that_isnt_there_says_so() {
    let tree = Tree::new("no-folder");
    tree.write(
        "/home/u/.profile",
        "if [ -d \"$HOME/bin\" ] ; then\n    PATH=\"$HOME/bin:$PATH\"\nfi\n",
    );
    let text = files(&tree, &[]);
    assert!(
        text.contains(
            "    line 2: PATH=/home/u/bin:$PATH  (not run: the `if` at ~/.profile:1 \
             checks for the folder ~/bin, and there isn't one)\n"
        ),
        "{text}"
    );
}

#[test]
fn long_commands_are_shortened_in_values() {
    // flatpak.sh: a 20-line `$(…)` made the line unreadable. Short ones stay as written.
    let tree = Tree::new("long-command");
    tree.write(
        "/etc/profile",
        "N=$(\n  printf '%s'\n    stuff\n)\nexport X=\"$N:/usr/share\"\nexport U=$(id -u)\n",
    );
    let text = files(&tree, &[]);
    assert!(
        text.contains(
            "    line 5: X=$(…):/usr/share  (partly known: `$(…)` is known only \
             when it runs; worked out from line 1)\n"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "    line 6: U=$(id -u)  (partly known: `$(id -u)` is known only when it runs)\n"
        ),
        "{text}"
    );
}

#[test]
fn reveal_shows_masked_values() {
    let tree = Tree::new("reveal");
    tree.write("/etc/environment.d/50-a.conf", "GH_TOKEN=fixture-secret\n");
    assert!(files(&tree, &["--reveal"]).contains("GH_TOKEN=fixture-secret"));
}

#[test]
fn json_is_the_view_with_secrets_left_out() {
    let tree = Tree::new("json");
    tree.write("/etc/profile", "export PATH=/usr/bin\n");
    tree.write("/etc/environment.d/50-a.conf", "GH_TOKEN=fixture-secret\n");
    let text = files(&tree, &["--json"]);
    assert!(!text.contains("fixture-secret"), "{text}");
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["format"], 1);
    assert_eq!(json["view"], "startup-files");
    let login = &json["groups"][0];
    assert_eq!(login["reader"]["fact"], "LoginShell");
    assert_eq!(login["files"][0]["lines"][0]["name"], "PATH");
    let token = &json["groups"][2]["files"][0]["lines"][0];
    assert_eq!(token["name"], "GH_TOKEN");
    assert_eq!(token["setting"]["value"], "Masked");

    let revealed = files(&tree, &["--json", "--reveal"]);
    assert!(revealed.contains("fixture-secret"), "{revealed}");
}

#[test]
fn name_problems_are_listed_under_their_group() {
    let tree = Tree::new("problems");
    tree.write(
        "/home/u/.profile",
        "export PATH=/usr/bin\nexport Path=/opt/bin\nexport http_proxy=http://a:3128\nexport HTTP_PROXY=http://b:3128\n",
    );
    let text = files(&tree, &[]);
    assert!(
        text.contains(
            "  Likely a mistake: `Path` differs from `PATH` only in upper and lower case, so it's a \
             different setting: programs that read `PATH` don't see it. (~/.profile:2)\n"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "  Likely a mistake: `http_proxy` and `HTTP_PROXY` are set to different values."
        ),
        "{text}"
    );
    // Neither proxy's value is in the problem.
    assert!(!text.contains("http://a:3128 "), "{text}");
}

/// Spec §10: list problems, by what each list's documentation says. `MANPATH`'s leading
/// `:` puts the default in, so it isn't one.
#[test]
fn list_problems_are_listed_under_their_group() {
    let tree = Tree::new("list-problems");
    tree.write(
        "/home/u/.profile",
        "export PATH=\"/usr/bin::bin:/usr/bin\"\nexport MANPATH=\":/opt/man\"\n",
    );
    let text = files(&tree, &[]);
    for expected in [
        "  Likely a mistake: `PATH` has an empty entry",
        "  Likely a mistake: `PATH` has `bin`, which doesn't start with `/`",
        "  Worth a look: `/usr/bin` is in `PATH` twice.",
    ] {
        assert!(text.contains(expected), "{expected}\n{text}");
    }
    assert!(!text.contains("`MANPATH` has"), "{text}");
}

/// Spec §7.1, §10: `~/.bash_profile` hides `~/.profile`, which sets things.
#[test]
fn a_startup_file_passed_over_is_worth_a_look() {
    let tree = Tree::new("not-read");
    tree.write("/home/u/.bash_profile", "export EDITOR=vim\n");
    tree.write("/home/u/.profile", "export PATH=\"$HOME/bin:$PATH\"\n");
    for command in [&["files"][..], &["show", "--terminal"][..]] {
        let output = run(&tree, command, &[]);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(
            text.contains(
                "`~/.profile` sets `PATH`, but bash doesn't read it here: it reads only the first \
                 of its startup files that exists, and that's `~/.bash_profile`. A line \
                 `. ~/.profile` in `~/.bash_profile` reads it too. (~/.profile:1)"
            ),
            "{text}"
        );
    }
}

/// Spec §7.4: a server is asked for one value, so only that one leaves it.
#[test]
fn one_name_is_revealed_and_the_others_stay_masked() {
    let tree = Tree::new("reveal-name");
    tree.write(
        "/home/u/.profile",
        "export API_TOKEN=fixture-one\nexport GH_TOKEN=fixture-two\n",
    );
    for command in [
        &["files", "--json"][..],
        &["show", "--terminal", "--json"][..],
    ] {
        let output = run(&tree, command, &["--reveal-name", "API_TOKEN"]);
        assert!(output.status.success(), "{output:?}");
        let json = String::from_utf8(output.stdout).unwrap();
        assert!(json.contains("fixture-one"), "{command:?}");
        assert!(!json.contains("fixture-two"), "{command:?}");
        // Nothing but a plain name: a shell on a server reads the command.
        let refused = run(&tree, command, &["--reveal-name", "A;reboot"]);
        assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    }
}
