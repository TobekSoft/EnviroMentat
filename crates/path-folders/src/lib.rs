//! Writes the folders the window adds to the user's own `PATH` (spec §10, Your `PATH`
//! folders). The only crate that writes outside the app's own settings (§11), and only two
//! files: the app's own list, and `~/.profile` once, with a copy kept beside it. Only the
//! window uses it: the CLI doesn't depend on it, so it can't write.

mod files;

use std::path::PathBuf;

use enviromentat_collect_local::startup::{Places, how_to_sources};
use enviromentat_core::RawText;
use enviromentat_core::how_to::Action;
use enviromentat_core::how_to::checks::{Check, checks};
use enviromentat_core::how_to::place::{Place, place};
use enviromentat_core::lists::OnDisk;
use enviromentat_core::path_folders::{self as folders, Edit, WhyNot};

use crate::files::Read;

/// The folders added here, as they are now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Current {
    /// In the order they are searched.
    pub folders: Vec<RawText>,
    /// `~/.profile` reads them.
    pub loaded: bool,
}

/// What a change will do, for the window to show before it is made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The folders after it, in the order they are searched.
    pub folders: Vec<RawText>,
    /// What it takes the first time; `None` once `~/.profile` reads the list.
    pub first: Option<First>,
    /// Every account can write to the new folder, so any of them could put a command there
    /// that this one then runs.
    pub others_can_write: bool,
}

/// The one change to `~/.profile`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct First {
    pub profile: RawText,
    /// The copy of `~/.profile` as it was.
    pub copy: RawText,
    /// Folders kept from before, whose line in `~/.profile` was taken out: they come back.
    pub also: Vec<RawText>,
}

/// The folders added here, or why they can't be changed.
pub fn current(places: &Places) -> Result<Current, WhyNot> {
    if files::am_root() {
        return Err(WhyNot::AsRoot);
    }
    let current = state(places)?.current;
    check_still_read(places, &current)?;
    Ok(current)
}

/// What `edit` will do, with nothing written, or why it can't be done.
pub fn plan(places: &Places, edit: &Edit) -> Result<Plan, WhyNot> {
    prepare(places, edit).map(|prepared| prepared.plan)
}

/// Makes the change, checking everything again first.
pub fn apply(places: &Places, edit: &Edit) -> Result<(), WhyNot> {
    let prepared = prepare(places, edit)?;
    let State { list, .. } = &prepared.state;
    // The list first, then the line that reads it: at no moment does the line read
    // something that isn't there.
    if let Some(folder) = list.path.parent() {
        std::fs::create_dir_all(folder).map_err(files::failed)?;
    }
    files::replace(list, &prepared.list_text)?;
    if let Some((profile, text, copy)) = &prepared.profile {
        let written = files::keep_copy(profile, copy).and_then(|()| files::replace(profile, text));
        if let Err(why) = written {
            // As it was, so a change that failed leaves nothing behind.
            files::put_back(list);
            return Err(why);
        }
    }
    Ok(())
}

/// The files as read, for one change.
struct State {
    current: Current,
    list: Read,
}

struct Prepared {
    plan: Plan,
    state: State,
    list_text: Vec<u8>,
    /// `~/.profile` as read, its new text, and where its copy goes.
    profile: Option<(Read, Vec<u8>, PathBuf)>,
}

fn state(places: &Places) -> Result<State, WhyNot> {
    let home = home(places);
    let list = files::read(places, &places.home.join(folders::FILE))?;
    let folders = match &list.text {
        None => Vec::new(),
        Some(text) => folders::read(text, &home).ok_or(WhyNot::EditedByHand)?,
    };
    // Only looked at here: whether it may be written matters only the first time.
    let profile = std::fs::read(places.real(&profile_path(places))).unwrap_or_default();
    Ok(State {
        current: Current {
            folders,
            loaded: folders::has_load_line(&profile),
        },
        list,
    })
}

fn prepare(places: &Places, edit: &Edit) -> Result<Prepared, WhyNot> {
    if files::am_root() {
        return Err(WhyNot::AsRoot);
    }
    // What is wrong with the folder is said first: it is the user's to put right, whatever
    // else is in the way.
    let mut others_can_write = false;
    if let Some(folder) = edit.new_folder() {
        check_folder(places, folder)?;
        others_can_write = files::others_can_write(places, folder);
    }
    let state = state(places)?;
    check_still_read(places, &state.current)?;
    let Current { folders, loaded } = &state.current;
    if let Some(folder) = edit.new_folder() {
        // One kept from before, and not read any more, is what adding it brings back.
        if folders.contains(folder) && *loaded {
            return Err(WhyNot::AddedAlready);
        }
        check_not_in_path(places, folder)?;
    }
    let kept: Vec<RawText> = folders
        .iter()
        .filter(|&folder| Some(folder) != edit.new_folder())
        .cloned()
        .collect();
    let after = edit
        .apply(if *loaded { folders } else { &kept })
        .ok_or(WhyNot::Gone)?;
    let list_text = folders::write(&after, &home(places)).map_err(WhyNot::Folder)?;

    // Taking a folder out, or moving one, only changes the app's own list: whatever reads it
    // goes on reading it, so there is nothing to ask about `~/.profile`.
    let profile = match (*loaded, edit.new_folder()) {
        (false, Some(_)) => Some(first_time(places)?),
        _ => None,
    };
    let first = profile.as_ref().map(|(read, _, copy)| First {
        profile: read.shown.clone(),
        copy: files::on_system(places, copy),
        also: kept,
    });
    Ok(Prepared {
        plan: Plan {
            folders: after,
            first,
            others_can_write,
        },
        state,
        list_text,
        profile,
    })
}

/// Refused once bash reads another file instead of the `~/.profile` that has the line: one
/// may come later, with some program's installer. The first time, [`first_time`] looks.
fn check_still_read(places: &Places, current: &Current) -> Result<(), WhyNot> {
    match how_to_sources(places).instead {
        Some(instead) if current.loaded => Err(WhyNot::ReadsInstead(instead.path)),
        _ => Ok(()),
    }
}

/// `~/.profile`, if it is one the app writes to, with its new text and its copy's path.
fn first_time(places: &Places) -> Result<(Read, Vec<u8>, PathBuf), WhyNot> {
    if let Some(instead) = how_to_sources(places).instead {
        return Err(WhyNot::ReadsInstead(instead.path));
    }
    let profile = files::read(places, &profile_path(places))?;
    let Some(before) = &profile.text else {
        return Err(WhyNot::NoProfile);
    };
    if !files::sh_reads(before)? {
        return Err(WhyNot::ProfileHasMistake);
    }
    let after = folders::with_load_line(before).ok_or(WhyNot::ProfileMayStop)?;
    if !files::sh_reads(&after)? {
        return Err(WhyNot::ProfileMayStop);
    }
    let copy = files::free_name(&profile.path, ".before-enviromentat");
    Ok((profile, after, copy))
}

fn check_folder(places: &Places, folder: &RawText) -> Result<(), WhyNot> {
    // Writing it says whether `PATH` can hold it.
    folders::write(std::slice::from_ref(folder), &home(places)).map_err(WhyNot::Folder)?;
    let sources = how_to_sources(places);
    let place = place(&add(folder), &sources, &|path| places.on_disk(path));
    if let Place::CreateFolder { at } = place {
        return Err(WhyNot::ComesByItself(at));
    }
    match places.on_disk(folder) {
        OnDisk::Folder => Ok(()),
        OnDisk::Missing => Err(WhyNot::NoSuchFolder),
        OnDisk::NotAFolder => Err(WhyNot::NotAFolder),
        OnDisk::CouldNotLook(_) => Err(WhyNot::CouldNotLook),
    }
}

/// Refused only when `PATH` is sure to have the folder everywhere: a second copy would do
/// nothing.
fn check_not_in_path(places: &Places, folder: &RawText) -> Result<(), WhyNot> {
    let sources = how_to_sources(places);
    let on_disk = |path: &RawText| places.on_disk(path);
    let action = add(folder);
    let place = place(&action, &sources, &on_disk);
    for check in checks(&action, &place, &sources, &on_disk) {
        if let Check::AlreadyInList {
            at,
            sure: true,
            terminals_only: false,
        } = check
        {
            return Err(WhyNot::InPathAlready(at));
        }
    }
    Ok(())
}

fn add(folder: &RawText) -> Action {
    Action::Add {
        name: "PATH".into(),
        folder: folder.clone(),
        at_end: false,
    }
}

fn home(places: &Places) -> RawText {
    files::raw(&places.home)
}

fn profile_path(places: &Places) -> PathBuf {
    places.home.join(".profile")
}

#[cfg(test)]
mod tests;
