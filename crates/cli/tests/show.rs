//! Runs the built `enviromentat show` with a cleared environment holding only
//! made-up variables, so no test sees the real machine's settings (spec §13).

use std::process::{Command, Output};

/// Runs `enviromentat show <args>` with exactly the fixture environment.
fn show(args: &[&str]) -> Output {
    // Cargo builds the binary for integration tests and gives its path here.
    Command::new(env!("CARGO_BIN_EXE_enviromentat"))
        .arg("show")
        .args(args)
        .env_clear()
        .env("LANG", "C")
        .env("API_TOKEN", "fixture-secret")
        .env("MULTI", "one\ntwo")
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn text_is_masked_by_default() {
    let text = stdout(&show(&[]));
    assert!(
        text.contains("(this program) · current user · this machine"),
        "{text}"
    );
    assert!(text.contains("API_TOKEN=••••••••\n"), "{text}");
    assert!(text.contains("LANG=C\n"), "{text}");
    assert!(text.contains("MULTI=one\\ntwo\n"), "{text}");
    assert!(!text.contains("fixture-secret"), "{text}");
}

#[test]
fn reveal_shows_the_value() {
    let text = stdout(&show(&["--reveal"]));
    assert!(text.contains("API_TOKEN=fixture-secret\n"), "{text}");
}

#[test]
fn json_is_masked_by_default_and_parses() {
    let json = stdout(&show(&["--json"]));
    assert!(!json.contains("fixture-secret"), "{json}");
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let names: Vec<_> = value["vars"]
        .as_array()
        .unwrap()
        .iter()
        .map(|var| var["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(names.contains(&"API_TOKEN"));
}

#[test]
fn json_reveal_shows_the_value() {
    let json = stdout(&show(&["--json", "--reveal"]));
    assert!(json.contains("fixture-secret"), "{json}");
}

#[test]
fn a_missing_process_is_a_clear_error() {
    // The kernel's largest possible pid is 4194304, so this one never exists.
    let output = show(&["--pid", "4294967295"]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("doesn't exist"), "{error}");
}

#[test]
fn it_calls_itself_by_the_name_people_type() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_enviromentat"))
        .arg("--version")
        .output()
        .unwrap();
    let said = String::from_utf8(output.stdout).unwrap();
    assert!(said.starts_with("enviromentat "), "{said}");
}
