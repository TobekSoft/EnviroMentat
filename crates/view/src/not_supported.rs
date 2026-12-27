//! The view in place of every other when no platform manifest matches this system
//! (spec §12): nothing is read, and the app says why, with what it found.

use serde::{Deserialize, Serialize};

use enviromentat_core::model::NotSupported;
use enviromentat_words as words;

use crate::FORMAT;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotSupportedView {
    pub format: u32,
    /// Which view this is, for a reader of the JSON: always "not-supported".
    pub view: String,
    /// What detection found, and how near a manifest came.
    pub fact: NotSupported,
    /// The same for people, in paragraphs.
    pub words: Vec<String>,
}

pub fn not_supported(refused: &NotSupported) -> NotSupportedView {
    NotSupportedView {
        format: FORMAT,
        view: "not-supported".to_string(),
        fact: refused.clone(),
        words: words::not_supported(refused),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enviromentat_core::model::Found;

    #[test]
    fn says_what_was_found_and_names_itself_in_json() {
        let refused = NotSupported {
            found: Box::new(Found {
                id: Some("fedora".to_string()),
                ..Found::default()
            }),
            near: None,
        };
        let view = not_supported(&refused);
        // Why, what was found, where to read how to add one: no "near" without a match.
        assert_eq!(view.words.len(), 3);
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["view"], "not-supported");
        assert_eq!(json["fact"]["found"]["id"], "fedora");
    }
}
