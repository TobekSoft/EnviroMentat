//! The table's column widths, kept between runs (spec §10): the screen's own state, so the
//! front end's, saved in the XDG state folder (`~/.local/state/enviromentat/gui.json`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The columns that can be resized, and the widths allowed, in pixels.
const COLUMNS: &[&str] = &["name", "value", "set-by"];
const WIDTHS: std::ops::RangeInclusive<u32> = 40..=4000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    /// Column name to width. A column not here takes the page's default.
    pub columns: BTreeMap<String, u32>,
}

impl Layout {
    /// Only known columns with sensible widths: the file may be old or edited by hand, and
    /// the page is never handed something it doesn't expect.
    fn checked(self) -> Self {
        Layout {
            columns: self
                .columns
                .into_iter()
                .filter(|(name, width)| COLUMNS.contains(&name.as_str()) && WIDTHS.contains(width))
                .collect(),
        }
    }
}

/// Where the layout is kept, if there is a state folder.
pub fn file() -> Option<PathBuf> {
    dirs::state_dir().map(|state| state.join("enviromentat").join("gui.json"))
}

/// The saved layout; the defaults if there's none, or it can't be read. A layout isn't
/// worth an error message: the worst case is columns at their default widths.
pub fn load(file: &Path) -> Layout {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str::<Layout>(&text).ok())
        .unwrap_or_default()
        .checked()
}

/// Saves `layout`, checked first, creating the folder if needed.
pub fn save(file: &Path, layout: Layout) -> Result<(), String> {
    let json = serde_json::to_string_pretty(&layout.checked()).map_err(|e| e.to_string())?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    std::fs::write(file, json + "\n").map_err(|e| format!("saving {}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!("enviromentat-layout-{}-{name}", std::process::id()))
            .join("gui.json")
    }

    #[test]
    fn saved_widths_come_back() {
        let file = temp("round-trip");
        let mut layout = Layout::default();
        layout.columns.insert("name".to_string(), 220);
        save(&file, layout.clone()).unwrap();
        assert_eq!(load(&file), layout);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn unknown_columns_and_odd_widths_are_dropped() {
        let file = temp("checked");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"columns":{"name":10,"value":500,"bogus":100}}"#).unwrap();
        assert_eq!(
            load(&file).columns.into_iter().collect::<Vec<_>>(),
            [("value".to_string(), 500)]
        );
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn a_missing_or_broken_file_means_defaults() {
        assert_eq!(load(Path::new("/nonexistent/gui.json")), Layout::default());
        let file = temp("broken");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(load(&file), Layout::default());
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}
