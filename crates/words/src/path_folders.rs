//! The words for the folders the window adds to `PATH` (spec §10). Paths are given whole:
//! the caller writes the home folder as `~`.

use enviromentat_core::RawText;
use enviromentat_core::path_folders::WhyNot;

use crate::how_to::{line_of, refused};
use crate::{get, join_list, text};

/// Why a change isn't made. `folder`: the new one, if any.
pub fn why_not(why: &WhyNot, folder: Option<&RawText>, home: &RawText) -> String {
    let folder = ("folder", text(folder.unwrap_or(&RawText::default())));
    let named = |file: &RawText| ("file", text(file));
    match why {
        WhyNot::Folder(why) => refused(*why, &"PATH".into(), home),
        WhyNot::NoSuchFolder => get("path-no-such-folder", &[folder]),
        WhyNot::NotAFolder => get("path-not-a-folder", &[folder]),
        WhyNot::CouldNotLook => get("path-could-not-look", &[folder]),
        WhyNot::AddedAlready => get("path-added-already", &[folder]),
        WhyNot::InPathAlready(at) => get(
            "path-in-path-already",
            &[folder, ("line-of", line_of(at).into())],
        ),
        WhyNot::ComesByItself(at) => get(
            "path-comes-by-itself",
            &[folder, ("line-of", line_of(at).into())],
        ),
        WhyNot::Gone => get("path-gone", &[]),
        WhyNot::AsRoot => get("path-as-root", &[]),
        WhyNot::NoProfile => get("path-no-profile", &[]),
        WhyNot::IsALink(file) => get("path-is-a-link", &[named(file)]),
        WhyNot::NotWritable(file) => get("path-not-writable", &[named(file)]),
        WhyNot::ProfileHasMistake => get("path-profile-has-mistake", &[]),
        WhyNot::ReadsInstead(file) => get("path-reads-instead", &[named(file)]),
        WhyNot::ProfileMayStop => get("path-profile-may-stop", &[]),
        WhyNot::EditedByHand => get("path-edited-by-hand", &[]),
        WhyNot::ChangedMeanwhile => get("path-changed-meanwhile", &[]),
        WhyNot::Failed(message) => get("path-failed", &[("message", message.clone().into())]),
    }
}

/// Every account can write to the folder.
pub fn others_can_write(folder: &RawText) -> String {
    get("path-others-can-write", &[("folder", text(folder))])
}

/// What goes in `~/.profile`, said before the line itself.
pub fn first() -> String {
    get("path-first", &[])
}

/// Where the copy of `~/.profile` is kept.
pub fn first_copy(copy: &RawText) -> String {
    get("path-first-copy", &[("copy", text(copy))])
}

/// How to put the copy back, said before the command.
pub fn first_undo() -> String {
    get("path-first-undo", &[])
}

/// Folders kept from before that come back.
pub fn also(folders: &[RawText]) -> String {
    let named: Vec<String> = folders
        .iter()
        .map(|folder| format!("`{}`", folder.to_string_lossy()))
        .collect();
    get("path-also", &[("folders", join_list(&named).into())])
}

#[cfg(test)]
mod tests {
    use super::*;
    use enviromentat_core::how_to::Refused;
    use enviromentat_core::model::Location;

    #[test]
    fn everything_has_its_words() {
        let at = Location {
            file: "~/.profile".into(),
            line: Some(26),
        };
        let mut said: Vec<String> = [
            WhyNot::Folder(Refused::NotAFullPath),
            WhyNot::NoSuchFolder,
            WhyNot::NotAFolder,
            WhyNot::CouldNotLook,
            WhyNot::AddedAlready,
            WhyNot::InPathAlready(at.clone()),
            WhyNot::ComesByItself(at),
            WhyNot::Gone,
            WhyNot::AsRoot,
            WhyNot::NoProfile,
            WhyNot::IsALink("/x".into()),
            WhyNot::NotWritable("/x".into()),
            WhyNot::ProfileHasMistake,
            WhyNot::ReadsInstead("/x".into()),
            WhyNot::ProfileMayStop,
            WhyNot::EditedByHand,
            WhyNot::ChangedMeanwhile,
            WhyNot::Failed("disk full".into()),
        ]
        .iter()
        .map(|why| why_not(why, Some(&"/x".into()), &"/home/u".into()))
        .collect();
        said.extend([
            others_can_write(&"/x".into()),
            first(),
            first_copy(&"/x".into()),
            first_undo(),
            also(&["/x".into(), "/y".into()]),
        ]);
        for words in said {
            // A missing message shows as its ID, a value not given as `{$name}`.
            assert!(
                !words.starts_with("path-") && !words.contains("{$"),
                "{words}"
            );
        }
    }
}
