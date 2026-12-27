//! About's "Report a problem" and "Suggest a feature" (spec §10): a new issue on GitHub,
//! opened in the user's browser with a few questions to answer. The user writes and posts
//! it; the app sends nothing itself. The not-supported page's guide opens the same way.

use std::path::Path;
use std::process::{Command, Stdio};

use enviromentat_core::system::os_release_pretty_name;
use enviromentat_words::Messages;
use serde::Deserialize;
use tauri::Url;

use crate::labels::FTL;

/// The page people are told of when no browser opens: short enough to read and type.
const ISSUES: &str = "https://github.com/TobekSoft/EnviroMentat/issues";
const GUIDE: &str = "https://github.com/TobekSoft/EnviroMentat/blob/main/docs/adding-a-distro.md";
const NEW_ISSUE: &str = "https://github.com/TobekSoft/EnviroMentat/issues/new";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum About {
    Problem,
    Suggestion,
}

/// Opens the form for a new issue.
pub fn open(about: About) -> Result<(), String> {
    let os_release = std::fs::read_to_string(Path::new("/etc/os-release")).unwrap_or_default();
    let system = os_release_pretty_name(&os_release);
    let messages = Messages::new(FTL);
    let form = form(&messages, about, system.as_deref());
    browse(form.as_ref().map_or(ISSUES, Url::as_str), ISSUES)
}

/// Opens how to add a distro (spec §12).
pub fn open_guide() -> Result<(), String> {
    browse(GUIDE, GUIDE)
}

/// Opens `address` in the browser. Waits for `xdg-open`, which with some browsers ends only
/// when they do, so this is called off the window's thread. An error is words for the page,
/// with `told`, the address to give people instead.
fn browse(address: &str, told: &str) -> Result<(), String> {
    // The address is one argument, never read by a shell (spec §11).
    let ended = Command::new("xdg-open")
        .arg(address)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match ended {
        Ok(status) if status.success() => Ok(()),
        _ => Err(Messages::new(FTL).get("report-not-opened", &[("address", told.into())])),
    }
}

/// The form's address, with its title and text filled in. What goes with it is the app's
/// version and the system's name, as About says: never a setting, a name or a path.
fn form(messages: &Messages, about: About, system: Option<&str>) -> Option<Url> {
    let version = env!("CARGO_PKG_VERSION");
    let (title, questions): (_, &[_]) = match about {
        About::Problem => (
            "report-title-problem",
            &["report-doing", "report-happened", "report-expected"],
        ),
        About::Suggestion => ("report-title-suggestion", &["report-wanted"]),
    };
    let mut body = format!("{}\n\n", messages.get("report-public", &[]));
    for question in questions {
        body.push_str(&format!("### {}\n\n\n\n", messages.get(question, &[])));
    }
    let system = system.unwrap_or("?");
    body.push_str(&format!("---\nEnviroMentat {version}, {system}\n"));
    let title = messages.get(title, &[("version", version.into())]);
    Url::parse_with_params(NEW_ISSUE, [("title", title), ("body", body)]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The title and text GitHub gets.
    fn filled_in(about: About, system: Option<&str>) -> (String, String) {
        let url = form(&Messages::new(FTL), about, system).unwrap();
        assert!(url.as_str().starts_with(NEW_ISSUE), "{url}");
        let mut pairs = url.query_pairs().map(|(_, value)| value.into_owned());
        (pairs.next().unwrap(), pairs.next().unwrap())
    }

    #[test]
    fn a_problem_asks_three_questions() {
        let (title, body) = filled_in(About::Problem, Some("Test Linux 1 & more"));
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(title, format!("EnviroMentat {version}: problem"));
        assert_eq!(body.matches("### ").count(), 3);
        assert!(body.contains("passwords"), "{body}");
        let last = format!("EnviroMentat {version}, Test Linux 1 & more\n");
        assert!(body.ends_with(&last), "{body}");
    }

    /// The page shows the address, and its button opens it: they have to be the same.
    #[test]
    fn the_guide_is_the_one_the_words_name() {
        let refused = enviromentat_core::model::NotSupported {
            found: Box::default(),
            near: None,
        };
        let words = enviromentat_words::not_supported(&refused);
        assert!(words.last().unwrap().ends_with(GUIDE), "{words:?}");
    }

    #[test]
    fn a_suggestion_asks_one() {
        let (title, body) = filled_in(About::Suggestion, None);
        assert!(title.ends_with(": suggestion"), "{title}");
        assert_eq!(body.matches("### ").count(), 1);
    }
}
