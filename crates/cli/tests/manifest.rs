//! Runs the built `enviromentat manifest check` on the built-in manifests with their
//! fixtures, and on made-up manifests and trees in the temp folder (spec §3).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A path from the repository's root.
fn repo(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn check(manifest: &Path, fixtures: Option<&Path>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_enviromentat"));
    command.args(["manifest", "check"]).arg(manifest);
    if let Some(fixtures) = fixtures {
        command.arg("--fixtures").arg(fixtures);
    }
    command.env_clear().output().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// A folder in the temp folder, removed when dropped.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "enviromentat-cli-manifest-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Temp(root)
    }

    fn write(&self, path: &str, content: &str) -> PathBuf {
        let real = self.0.join(path);
        fs::create_dir_all(real.parent().unwrap()).unwrap();
        fs::write(&real, content).unwrap();
        real
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A small manifest for a made-up distro, `test` 1.0, with one `<sets-nothing>` file.
const MADE_UP: &str = r#"<platform id="test" name="Test Linux" format="1">
  <detect os-release-id="test" init="systemd" login-shell="/bin/bash"/>
  <checked release="1.0" how="fixtures" fixtures="fixtures/test"/>
  <reader name="login-shell" format="shell">
    <file path="/etc/profile"/>
    <sets-nothing path="/etc/helpers.sh"/>
  </reader>
</platform>
"#;

/// A tree `MADE_UP` fits, its `/etc/helpers.sh` holding `helpers`.
fn made_up_fixtures(temp: &Temp, release: &str, helpers: &str) -> PathBuf {
    temp.write(
        "fixtures/tree/etc/os-release",
        &format!("ID=test\nVERSION_ID=\"{release}\"\n"),
    );
    temp.write("fixtures/tree/proc/1/comm", "systemd\n");
    temp.write(
        "fixtures/tree/etc/passwd",
        "u:x:1000:1000::/home/u:/bin/bash\n",
    );
    temp.write(
        "fixtures/tree/etc/profile",
        "export EDITOR=vim\n. /etc/helpers.sh\n",
    );
    temp.write("fixtures/tree/etc/helpers.sh", helpers);
    temp.0.join("fixtures")
}

#[test]
fn a_built_in_manifest_loads_on_its_own() {
    let output = check(&repo("platforms/ubuntu.xml"), None);
    assert!(output.status.success(), "{output:?}");
    assert!(
        stdout(&output).contains("loaded, no problems"),
        "{output:?}"
    );
}

/// Each built-in manifest against its own fixtures: the claims hold, and what each
/// reader reads is shown, as `files` shows it.
#[test]
fn a_built_in_manifest_bears_out_against_its_fixtures() {
    for id in ["ubuntu", "linuxmint"] {
        let output = check(
            &repo(&format!("platforms/{id}.xml")),
            Some(&repo(&format!("fixtures/{id}"))),
        );
        assert!(output.status.success(), "{id}: {output:?}");
        let text = stdout(&output);
        assert!(text.contains("its claims hold"), "{id}: {text}");
        assert!(text.contains("/etc/profile.d/"), "{id}: {text}");
    }
}

#[test]
fn every_problem_is_listed_and_the_exit_code_is_1() {
    let temp = Temp::new("invalid");
    let manifest = temp.write(
        "bad.xml",
        &MADE_UP
            .replace(r#"id="test""#, r#"id="Not OK""#)
            .replace(r#"name="Test Linux""#, r#"name="""#),
    );
    let output = check(&manifest, None);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = stdout(&output);
    assert!(text.contains("2 problems"), "{text}");
    assert!(text.contains(r#"id "Not OK""#), "{text}");
    assert!(text.contains("the name is empty"), "{text}");
}

#[test]
fn a_manifest_that_isnt_read_says_why() {
    let temp = Temp::new("unread");
    let manifest = temp.write("bad.xml", r#"<platform id="x" format="9"/>"#);
    let output = check(&manifest, None);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(stdout(&output).contains("format 9"), "{output:?}");
}

#[test]
fn a_made_up_manifest_bears_out_against_its_fixtures() {
    let temp = Temp::new("made-up");
    let manifest = temp.write("test.xml", MADE_UP);
    let fixtures = made_up_fixtures(&temp, "1.0", "helper() { :; }\n");
    let output = check(&manifest, Some(&fixtures));
    assert!(output.status.success(), "{output:?}");
    let text = stdout(&output);
    assert!(text.contains("its claims hold"), "{text}");
    assert!(text.contains("EDITOR=vim"), "{text}");
}

/// The checks the test suite runs on the built-in manifests, and two more: the tree is
/// detected as this manifest, and its release is one `<checked>` lists.
#[test]
fn claims_the_fixtures_dont_bear_out_are_listed() {
    let temp = Temp::new("claims");
    let manifest = temp.write(
        "test.xml",
        &MADE_UP.replace(
            "</platform>",
            r#"  <reader name="environment-d" format="environment-d">
    <merged-folders suffix=".conf"><folder path="/usr/lib/environment.d"/></merged-folders>
    <runs-programs>
      <folder path="/usr/lib/gen"/>
      <reads-the-above path="/usr/lib/gen/reader"/>
    </runs-programs>
  </reader>
</platform>"#,
        ),
    );
    let fixtures = made_up_fixtures(&temp, "2.0", "export LEAK=1\n");
    let output = check(&manifest, Some(&fixtures));
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = stdout(&output);
    assert!(text.contains("line 1: an exported assignment"), "{text}");
    assert!(
        text.contains(r#"<reads-the-above path="/usr/lib/gen/reader">"#),
        "{text}"
    );
    assert!(text.contains("2.0"), "{text}");
    // No view when a claim fails: it would be read by rules the tree doesn't bear out.
    assert!(!text.contains("EDITOR=vim"), "{text}");
}

#[test]
fn fixtures_of_another_distro_are_not_detected_as_this_one() {
    let output = check(
        &repo("platforms/linuxmint.xml"),
        Some(&repo("fixtures/ubuntu")),
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = stdout(&output);
    assert!(text.contains("isn't detected as this manifest"), "{text}");
    assert!(text.contains("ID ubuntu"), "{text}");
    // Only what was found: the rest of the not-supported page is for users, not for
    // someone writing a manifest.
    assert!(!text.contains("Not supported here"), "{text}");
}
