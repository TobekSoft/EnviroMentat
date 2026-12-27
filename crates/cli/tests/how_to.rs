//! Runs the built `enviromentat how-to` on the made-up accounts in `fixtures/`, with a
//! cleared environment, so no test sees the real machine's settings (spec §13).

use std::path::Path;
use std::process::{Command, Output};

/// Runs `enviromentat how-to <args>` for the made-up user of `fixtures/<distro>`.
fn how_to(distro: &str, args: &[&str]) -> Output {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(distro)
        .join("tree");
    Command::new(env!("CARGO_BIN_EXE_enviromentat"))
        .arg("how-to")
        .args(args)
        .arg("--root")
        .arg(tree)
        .args(["--home", "/home/u"])
        .env_clear()
        .output()
        .unwrap()
}

/// What it prints, when it has an answer.
fn answer(distro: &str, args: &[&str]) -> String {
    let output = how_to(distro, args);
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn the_whole_answer_on_stock_mint() {
    let text = answer("linuxmint", &["add", "PATH", "/home/u/tools/bin"]);
    let whole = "Check first
  - There is no folder `~/tools/bin`. The line does nothing until there is one.

To add `~/tools/bin` to `PATH` each time you log in:

  1. Open this file in a text editor: `/home/u/.profile`
     Its name starts with a dot, so the file manager hides it: press Ctrl+H there to show it.
  2. Add this line at the very end, change nothing else, and save:

         export PATH=\"$HOME/tools/bin:$PATH\"

  3. Log out and back in. Opening a new terminal isn't enough.
  4. To check that it worked, run this in a terminal:

         enviromentat show --terminal --filter PATH

Good to know
  - This adds it for all your programs, in terminals and on the desktop.
  - Nothing this app reads after it replaces `PATH`, so the folder stays in it.
  - Not checked: the files bash loads for completing commands with the Tab key. They are unlikely to change `PATH`.
";
    assert_eq!(text, whole);
}

#[test]
fn what_undoes_it_is_said_before_the_steps() {
    // The stock `~/.bashrc` sets it through `dircolors`.
    let text = answer("linuxmint", &["set", "LS_COLORS=x"]);
    let undoes = text.find("terminals will go by that line instead").unwrap();
    assert!(undoes < text.find("  1. ").unwrap(), "{text}");
    assert!(!text.contains("this value wins"), "{text}");
}

#[test]
fn bash_own_settings_need_no_new_login() {
    let text = answer("linuxmint", &["set", "HISTSIZE=5000"]);
    assert!(
        text.contains("  1. Open this file in a text editor: `/home/u/.bashrc`"),
        "{text}"
    );
    assert!(text.contains("  3. Open a new terminal."), "{text}");
    assert!(
        !text.contains("Log out") && !text.contains("  4. "),
        "{text}"
    );
}

#[test]
fn a_folder_the_profile_already_adds_only_has_to_be_there() {
    let text = answer("linuxmint", &["add", "PATH", "/home/u/.local/bin"]);
    assert!(
        text.contains("  1. Create the folder `~/.local/bin`. No new line"),
        "{text}"
    );
    assert!(!text.contains("export PATH"), "{text}");
}

#[test]
fn the_help_says_when_to_use_it() {
    let output = how_to("linuxmint", &["--help"]);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("Use this when instructions tell you"),
        "{text}"
    );
    assert!(text.contains("how-to add PATH ~/tools/bin"), "{text}");
}

#[test]
fn without_a_desktop_desktop_apps_arent_mentioned() {
    let text = answer("ubuntu", &["set", "EDITOR=nano"]);
    assert!(!text.contains("desktop"), "{text}");
}

#[test]
fn a_mistake_is_said_before_the_line() {
    let text = answer("linuxmint", &["set", "Path=/opt/x"]);
    assert!(
        text.starts_with("Check first\n  - Did you mean `PATH`?"),
        "{text}"
    );
}

#[test]
fn a_secret_shows_only_when_asked_for() {
    // By its name, by its value, and where the answer says what to write instead.
    for assignment in [
        "API_TOKEN=fixture-secret",
        "DB=postgres://sam:fixture-secret@host/db",
        "API_TOKEN=~/fixture-secret",
    ] {
        for extra in [&[][..], &["--json"]] {
            let args = [&["set", assignment], extra].concat();
            let text = answer("linuxmint", &args);
            assert!(!text.contains("fixture-secret"), "{text}");
            assert!(text.contains("••••••••"), "{text}");
        }
        let text = answer("linuxmint", &["set", assignment, "--reveal"]);
        assert!(text.contains("fixture-secret"), "{text}");
    }
}

#[test]
fn a_folder_goes_at_the_front_or_the_end() {
    let front = answer("linuxmint", &["add", "PATH", "/opt/x"]);
    assert!(
        front.contains("\n         export PATH=\"/opt/x:$PATH\"\n"),
        "{front}"
    );
    let end = answer("linuxmint", &["add", "PATH", "/opt/x", "--end"]);
    assert!(
        end.contains("\n         export PATH=\"$PATH:/opt/x\"\n"),
        "{end}"
    );
}

#[test]
fn nothing_to_remove_gives_no_line() {
    let text = answer("linuxmint", &["unset", "EDITOR"]);
    assert_eq!(
        text,
        "No file this app reads sets `EDITOR`, so there is nothing to remove.\n"
    );
}

#[test]
fn a_file_bash_reads_instead_is_named() {
    let text = answer("golden", &["set", "EDITOR=nano"]);
    assert!(
        text.contains("bash reads `~/.bash_login` and not"),
        "{text}"
    );
    assert!(!text.contains("this value wins"), "{text}");
}

#[test]
fn what_has_no_line_fails_and_says_why() {
    let refused = how_to("linuxmint", &["set", "UID=0"]);
    assert_eq!(refused.status.code(), Some(1));
    let text = String::from_utf8(refused.stdout).unwrap();
    assert!(text.starts_with("`UID` can't be changed"), "{text}");
    // Without a `=`, what was typed isn't repeated: it could be a secret.
    let no_equals = how_to("linuxmint", &["set", "fixture-secret"]);
    assert_eq!(no_equals.status.code(), Some(1));
    let error = String::from_utf8(no_equals.stderr).unwrap();
    assert!(error.contains("JAVA_HOME=") && !error.contains("fixture-secret"));
}
