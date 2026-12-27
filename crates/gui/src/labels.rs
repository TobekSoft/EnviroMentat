//! The GUI's own labels, from `locales/en/gui.ftl` (Fluent, spec §5), sent to the page all at
//! once, with the text of "Where settings come from", which is the words crate's so the CLI
//! can print it too. The words for facts come with each view instead.

use std::collections::BTreeMap;

use enviromentat_words::{self as words, Messages};

pub const FTL: &str = include_str!("../locales/en/gui.ftl");

/// Every label, by ID. A variable comes out as Fluent's own mark for a value not given,
/// `{$name}`, for the page to fill in; only About's versions are known here.
pub fn all() -> BTreeMap<String, String> {
    let messages = Messages::new(FTL);
    let webkit = tauri::webview_version().unwrap_or_else(|_| "?".into());
    let versions = [
        ("app-version", env!("CARGO_PKG_VERSION").into()),
        ("tauri-version", tauri::VERSION.into()),
        ("webkit-version", webkit.into()),
    ];
    ids(FTL)
        .map(|id| (id.to_string(), messages.get(id, &versions)))
        .chain(words::ABOUT.map(|id| (id.to_string(), words::label(id))))
        .collect()
}

/// The IDs of the messages in a Fluent file: each starts a line with `id =` (Fluent's
/// syntax: an identifier at the very start of a line). Comments start with `#`, and a
/// message's continuation lines are indented, so neither matches.
fn ids(ftl: &str) -> impl Iterator<Item = &str> {
    ftl.lines().filter_map(|line| {
        let (id, _) = line.split_once(" =")?;
        let is_id = id
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        is_id.then_some(id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_come_out_as_gaps_to_fill_in() {
        let labels = all();
        assert_eq!(labels["column-name"], "Name");
        assert_eq!(
            labels["matching"],
            "Matching “{$filter}”: {$shown} of {$all} settings."
        );
    }

    #[test]
    fn about_says_which_versions_these_are() {
        let labels = all();
        let version = format!("Version {}", env!("CARGO_PKG_VERSION"));
        assert_eq!(labels["app-about-version"], version);
        let built_with = &labels["app-about-built-with"];
        assert!(built_with.contains(tauri::VERSION), "{built_with}");
        assert!(!built_with.contains(['$', '?']), "{built_with}");
    }

    #[test]
    fn every_message_is_found() {
        let labels = all();
        // A message the scan missed would be absent; one it misread would format as its
        // own ID (the loader's sign of a missing message).
        let in_file = FTL.lines().filter(|line| line.contains(" = ")).count();
        assert_eq!(labels.len(), in_file + words::ABOUT.len());
        for (id, text) in &labels {
            assert_ne!(id, text, "{id} didn't load");
        }
    }

    #[test]
    fn comments_and_continuations_are_not_ids() {
        let ftl = "# a = comment\nreal = Yes\n    indented = no\n";
        assert_eq!(ids(ftl).collect::<Vec<_>>(), ["real"]);
    }
}
