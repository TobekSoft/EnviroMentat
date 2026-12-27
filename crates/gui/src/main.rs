//! The desktop front end (spec §4, §10): a Tauri window whose page (`ui/`) presents the
//! views. Rust decides; the page shows. Each command below is one named request; the work
//! is in the modules, which are tested without a window.

mod labels;
mod layout;
mod path;
mod report;
mod server;
mod session;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use enviromentat_collect_local::startup::Places;
use enviromentat_collect_remote::Tools;
use enviromentat_core::model::NotSupported;
use enviromentat_core::server::ServerName;
use enviromentat_view::files::FilesView;
use enviromentat_view::not_supported::not_supported;
use enviromentat_words::server as say;
use tauri::{Manager as _, State, WebviewWindow};

use crate::layout::Layout;
use crate::path::{Answer, AskedPath, PathState};
use crate::server::Remote;
use crate::session::{Answered, Asked, AskedFiles, Session, Shown};

/// What the window keeps between requests. Three locks, since logging in to a server can
/// wait minutes for the user, and this computer's settings mustn't wait with it.
#[derive(Default)]
struct Window {
    session: Mutex<Session>,
    remote: Mutex<Remote>,
    /// The server chosen last; `None` for this computer.
    showing: Mutex<Option<ServerName>>,
}

/// Locks `mutex`. A poisoned lock means an earlier request panicked; what it kept is still
/// usable.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The GUI's own labels (Fluent), for the page to show.
#[tauri::command]
fn labels() -> BTreeMap<String, String> {
    labels::all()
}

/// The flat view, as asked, or why there is none: no platform manifest fits this system
/// (spec §12), or the server can't be reached. `(async)` runs it off the window's thread, so
/// reading the files never freezes the window.
#[tauri::command(async)]
fn view(kept: State<'_, Window>, window: WebviewWindow, asked: Asked) -> Result<Answered, String> {
    let server = asked.server.as_deref().map(named).transpose()?;
    *lock(&kept.showing) = server.clone();
    // The window's own title says which computer too (spec §10). Not worth failing for.
    let _ = window.set_title(&match &server {
        Some(server) => format!("{} - EnviroMentat", server.as_str()),
        None => "EnviroMentat".to_string(),
    });
    let Some(server) = server else {
        // Closes the connection to a server shown before. One still being logged in to holds
        // the lock, and closes when it finds that it isn't wanted any more (below).
        if let Ok(mut remote) = kept.remote.try_lock() {
            *remote = Remote::default();
        }
        return local_view(&kept, asked);
    };
    let mut remote = lock(&kept.remote);
    let wanted = || lock(&kept.showing).as_ref() == Some(&server);
    // While this waited for the lock, another computer was chosen: no password window for a
    // server nobody is looking at.
    if !wanted() {
        return Err("another computer was chosen".to_string());
    }
    let answered = remote.view(&server, tools()?, asked);
    if !wanted() {
        *remote = Remote::default();
    }
    Ok(answered)
}

fn local_view(kept: &Window, asked: Asked) -> Result<Answered, String> {
    let shown = match places()? {
        Ok(places) => {
            let session_type = std::env::var_os("XDG_SESSION_TYPE");
            let view = lock(&kept.session).view(&places, session_type.as_deref(), asked)?;
            Shown::Flat(Box::new(view))
        }
        Err(refused) => Shown::NotSupported(not_supported(&refused)),
    };
    let band = Vec::new();
    Ok(Answered { shown, band })
}

/// The startup-files view, for By place. The page asks for it after `view`, which has
/// already said so when this system isn't supported.
#[tauri::command(async)]
fn files(kept: State<'_, Window>, asked: AskedFiles) -> Result<FilesView, String> {
    if let Some(server) = &asked.server {
        return lock(&kept.remote).files(&named(server)?, tools()?, asked);
    }
    let places = places()?.map_err(|_| "this system isn't supported".to_string())?;
    Ok(session::files(&places, asked))
}

/// A server's name as the page sends it back.
fn named(name: &str) -> Result<ServerName, String> {
    ServerName::parse(name).ok_or_else(say::not_a_name)
}

/// What a connection uses: the CLI beside this program, and a folder only this user can open,
/// emptied when they log out.
fn tools() -> Result<Tools, String> {
    let beside = std::env::current_exe().map_err(|error| error.to_string())?;
    let folder = dirs::runtime_dir()
        .or_else(dirs::cache_dir)
        .ok_or("there is no folder to keep the connection in")?;
    Ok(Tools::system(&beside, folder.join("enviromentat")))
}

/// The servers added to the list.
#[tauri::command]
fn servers() -> Result<Vec<ServerName>, String> {
    server::list_file().map_or_else(|| Ok(Vec::new()), |file| server::list(&file))
}

/// Adds a server, as typed, and gives its name in the list.
#[tauri::command]
fn add_server(typed: String) -> Result<ServerName, String> {
    let file = server::list_file().ok_or("there is no settings folder to keep it in")?;
    server::add(&file, &typed)
}

/// Takes a server off the list.
#[tauri::command]
fn remove_server(name: String) -> Result<(), String> {
    let file = server::list_file().ok_or("there is no settings folder")?;
    server::remove(&file, &name)
}

/// The folders added to `PATH` in the window: whether they can be changed, and which aren't
/// in use yet (spec §10).
#[tauri::command(async)]
fn path_state(kept: State<'_, Window>) -> Result<PathState, String> {
    if lock(&kept.showing).is_some() {
        return Ok(PathState {
            why_not: Some(say::paths_here_only()),
            waiting: Vec::new(),
        });
    }
    let places = places()?.map_err(|_| "this system isn't supported".to_string())?;
    let in_use = std::env::var_os("PATH").unwrap_or_default();
    Ok(path::state(&places, &in_use))
}

/// Changes those folders, or says what has to be looked at first, or why it can't. The one
/// request that writes the user's own files. Refused while a server is shown (spec §8): what
/// is on screen then isn't what would change.
#[tauri::command(async)]
fn change_path(kept: State<'_, Window>, asked: AskedPath) -> Result<Answer, String> {
    if lock(&kept.showing).is_some() {
        return Err(say::paths_here_only());
    }
    let places = places()?.map_err(|_| "this system isn't supported".to_string())?;
    Ok(path::change(&places, &asked))
}

/// The table's saved column widths.
#[tauri::command]
fn layout() -> Layout {
    layout::file()
        .map(|file| layout::load(&file))
        .unwrap_or_default()
}

/// Saves the table's column widths.
#[tauri::command]
fn save_layout(layout: Layout) -> Result<(), String> {
    let file = layout::file().ok_or("there is no state folder to keep it in")?;
    layout::save(&file, layout)
}

/// Opens a new issue on GitHub in the browser (spec §10). `(async)`: it waits for the program
/// that opens it.
#[tauri::command(async)]
fn report(about: report::About) -> Result<(), String> {
    report::open(about)
}

/// Opens the guide to adding a distro, from the not-supported page (spec §12).
#[tauri::command(async)]
fn guide() -> Result<(), String> {
    report::open_guide()
}

/// Where the startup files are: this machine, or a made-up tree for trying the window
/// without real data (`ENVIROMENTAT_ROOT=<dir> ENVIROMENTAT_HOME=/home/u`, as the CLI's
/// hidden `--root` and `--home`). The inner `Result` is detection's (spec §12).
fn places() -> Result<Result<Places, NotSupported>, String> {
    let home = match std::env::var_os("ENVIROMENTAT_HOME") {
        Some(home) => PathBuf::from(home),
        None => std::env::home_dir().ok_or("couldn't find the home folder")?,
    };
    // A made-up tree never asks this machine's user manager (spec §7.1).
    Ok(match std::env::var_os("ENVIROMENTAT_ROOT") {
        Some(root) => Places::fake(PathBuf::from(root), home),
        None => Places::this_machine(home),
    })
}

fn main() {
    let result = tauri::Builder::default()
        .manage(Window::default())
        .invoke_handler(tauri::generate_handler![
            labels,
            view,
            files,
            layout,
            save_layout,
            path_state,
            change_path,
            servers,
            add_server,
            remove_server,
            report,
            guide
        ])
        .build(tauri::generate_context!());
    match result {
        Ok(app) => app.run(|app, event| {
            // The process ends without dropping what it keeps, so the connection is closed
            // here. One still being logged in to isn't waited for.
            if let tauri::RunEvent::Exit = event
                && let Ok(mut remote) = app.state::<Window>().remote.try_lock()
            {
                *remote = Remote::default();
            }
        }),
        Err(error) => {
            eprintln!("enviromentat-gui: the window couldn't start: {error}");
            std::process::exit(1);
        }
    }
}
