//! A server in the window (spec §7.4): the connection to the one shown, the views it sent,
//! and the list of servers added, kept in the app's settings.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use enviromentat_collect_remote::{Asked as Ask, Connection, Tools};
use enviromentat_core::RawText;
use enviromentat_core::server::{ServerName, Trouble};
use enviromentat_view::files::FilesView;
use enviromentat_view::flat::{self, FlatView};
use enviromentat_view::not_supported::NotSupportedView;
use enviromentat_words::server as say;
use serde::{Deserialize, Serialize};

use crate::session::{Answered, Asked, AskedFiles, Shown, TroubleView};

/// The server shown, if any: its connection and what it sent. A search is answered from
/// here; only a refresh or a reveal asks the server again.
#[derive(Default)]
pub struct Remote {
    connection: Option<Connection>,
    /// The values revealed in the views below: another set means asking again.
    revealed: Vec<RawText>,
    flat: Option<FlatView>,
    files: Option<FilesView>,
    /// The last capture, for Refresh to compare with, as for this computer.
    last: Option<FlatView>,
    /// The capture before that, for what the last refresh marked.
    before: Option<FlatView>,
}

/// What a server answered in place of a flat view.
enum Other {
    NotSupported(NotSupportedView),
    Trouble(Trouble),
}

impl From<Trouble> for Other {
    fn from(trouble: Trouble) -> Self {
        Other::Trouble(trouble)
    }
}

impl Remote {
    /// The flat view of `server`, as asked, logging in first if it isn't the one shown.
    pub fn view(&mut self, server: &ServerName, tools: Tools, asked: Asked) -> Answered {
        let mut band = vec![say::band(server)];
        let shown = match self.flat(server, tools, asked) {
            Ok(view) => Shown::Flat(Box::new(view)),
            Err(Other::NotSupported(view)) => Shown::NotSupported(view),
            Err(Other::Trouble(trouble)) => {
                band.clear();
                Shown::Trouble(trouble_view(&trouble, server))
            }
        };
        if !band.is_empty() && self.connection.as_ref().is_some_and(|c| c.copied) {
            band.push(say::copied());
        }
        Answered { shown, band }
    }

    fn flat(&mut self, server: &ServerName, tools: Tools, asked: Asked) -> Result<FlatView, Other> {
        if self.connection.as_ref().map(Connection::server) != Some(server) {
            // Dropping the old one closes it.
            *self = Remote::default();
            self.connection = Some(Connection::open(
                server.clone(),
                tools.clone(),
                asked.accept_new,
            )?);
        }
        self.forget_unless_revealed(&asked.reveal);
        if asked.refresh {
            self.files = None;
        }
        let fetched = match (&self.flat, asked.refresh) {
            (Some(flat), false) => flat.clone(),
            _ => {
                let json = self.ask(server, tools, Ask::Flat, &asked.reveal)?;
                let view = read_flat(&json)?.on_server(server);
                self.flat = Some(view.clone());
                view
            }
        };
        if asked.refresh {
            self.before = self.last.take();
        }
        let shown = match &self.before {
            Some(before) => flat::refresh(before, fetched.clone())
                .map_err(|_| Trouble::NotUnderstood(String::new()))?,
            None => fetched.clone(),
        };
        if self.last.is_none() {
            self.last = Some(fetched);
        }
        Ok(shown.search(asked.filter.filter(|text| !text.is_empty())))
    }

    /// The startup-files view of the server shown. The page asks after [`Remote::view`],
    /// which logged in.
    pub fn files(
        &mut self,
        server: &ServerName,
        tools: Tools,
        asked: AskedFiles,
    ) -> Result<FilesView, String> {
        self.forget_unless_revealed(&asked.reveal);
        let view = match &self.files {
            Some(files) => files.clone(),
            None => {
                let failed = |trouble: Trouble| say::trouble(&trouble, server).join(" ");
                let json = self
                    .ask(server, tools, Ask::Files, &asked.reveal)
                    .map_err(failed)?;
                let view: FilesView = serde_json::from_slice(&json)
                    .map_err(|error| failed(Trouble::NotUnderstood(error.to_string())))?;
                let view = view.on_server(server);
                self.files = Some(view.clone());
                view
            }
        };
        Ok(view.search(asked.filter.filter(|text| !text.is_empty())))
    }

    /// Asks the server, logging in again once if the connection was lost meanwhile (the
    /// computer slept, the server restarted).
    fn ask(
        &mut self,
        server: &ServerName,
        tools: Tools,
        ask: Ask,
        reveal: &[RawText],
    ) -> Result<Vec<u8>, Trouble> {
        if let Some(connection) = &self.connection {
            match connection.view(ask, reveal) {
                Err(Trouble::NoAnswer(_)) => {}
                answer => return answer,
            }
        }
        self.connection = None;
        let connection = Connection::open(server.clone(), tools, false)?;
        // `insert` puts it in its place and lends it back.
        self.connection.insert(connection).view(ask, reveal)
    }

    /// Drops the views if they hold other revealed values than these.
    fn forget_unless_revealed(&mut self, reveal: &[RawText]) {
        if self.revealed != reveal {
            self.flat = None;
            self.files = None;
            self.revealed = reveal.to_vec();
        }
    }
}

/// The flat view in `json`, or what it holds instead.
fn read_flat(json: &[u8]) -> Result<FlatView, Other> {
    // It names itself, as every view does.
    #[derive(Deserialize)]
    struct Named {
        view: String,
    }
    let odd = |error: serde_json::Error| Trouble::NotUnderstood(error.to_string());
    let named: Named = serde_json::from_slice(json).map_err(odd)?;
    if named.view == "not-supported" {
        return Err(Other::NotSupported(
            serde_json::from_slice(json).map_err(odd)?,
        ));
    }
    Ok(serde_json::from_slice(json).map_err(odd)?)
}

fn trouble_view(trouble: &Trouble, server: &ServerName) -> TroubleView {
    TroubleView {
        view: "trouble",
        words: say::trouble(trouble, server),
        said: say::said(trouble).map(str::to_string),
        agree: matches!(trouble, Trouble::NewServer { .. }),
    }
}

/// The servers added, in the order they were (`~/.config/enviromentat/servers.json`).
#[derive(Debug, Default, Serialize, Deserialize)]
struct List {
    servers: Vec<String>,
}

pub fn list_file() -> Option<PathBuf> {
    dirs::config_dir().map(|config| config.join("enviromentat").join("servers.json"))
}

/// The names in the list: none if there's no list yet. One that isn't a server's name (the
/// file may be edited by hand) is left out. A list that can't be read is an error, so that
/// it's never taken for an empty one and written over.
pub fn list(file: &Path) -> Result<Vec<ServerName>, String> {
    let odd = |error: String| say::list_not_read(&file.display().to_string(), &error);
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(odd(error.to_string())),
    };
    let list: List = serde_json::from_str(&text).map_err(|error| odd(error.to_string()))?;
    let names = list.servers.iter();
    Ok(names.filter_map(|name| ServerName::parse(name)).collect())
}

/// Adds what was typed to the list, unless it's there, and gives the name as it is there.
pub fn add(file: &Path, typed: &str) -> Result<ServerName, String> {
    let name = ServerName::parse(typed).ok_or_else(say::not_a_name)?;
    let mut names = list(file)?;
    if !names.contains(&name) {
        names.push(name.clone());
        save(file, &names)?;
    }
    Ok(name)
}

pub fn remove(file: &Path, name: &str) -> Result<(), String> {
    let mut names = list(file)?;
    names.retain(|other| other.as_str() != name);
    save(file, &names)
}

fn save(file: &Path, names: &[ServerName]) -> Result<(), String> {
    let list = List {
        servers: names.iter().map(|name| name.as_str().to_string()).collect(),
    };
    let json = serde_json::to_string_pretty(&list).map_err(|error| error.to_string())?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    std::fs::write(file, json + "\n").map_err(|error| format!("{}: {error}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use enviromentat_view::Value;

    /// A folder for one test, removed when dropped, with the stand-ins of `collect-remote`'s
    /// tests as the server and, as the CLI there, a script that prints the golden views.
    struct Fake(PathBuf);

    impl Fake {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir()
                .join(format!("enviromentat-gui-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(folder.join("home")).unwrap();
            let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden");
            let program = format!(
                "#!/bin/sh\necho \"$*\" >>\"$HOME/asked\"\ncase $1 in\n\
                 show) cat '{0}/flat.json';;\nfiles) cat '{0}/startup-files.json';;\nesac\n",
                golden.display()
            );
            for (file, text) in [
                ("known", ""),
                ("methods", "password"),
                ("password", "right"),
                ("program", &program),
            ] {
                std::fs::write(folder.join(file), text).unwrap();
            }
            Fake(folder)
        }

        fn tools(&self) -> Tools {
            let stand_in =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../collect-remote/tests/stand-in");
            Tools {
                ssh: stand_in.join("ssh"),
                askpass: Some(stand_in.join("askpass")),
                program: self.0.join("program"),
                folder: self.0.join("sockets"),
            }
        }

        fn asked(&self) -> Vec<String> {
            let asked = std::fs::read_to_string(self.0.join("home/asked")).unwrap();
            let views = asked.lines().filter(|line| *line != "--version");
            views.map(str::to_string).collect()
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn name(name: &str) -> ServerName {
        ServerName::parse(name).unwrap()
    }

    fn flat_of(answered: Answered) -> FlatView {
        match answered.shown {
            Shown::Flat(view) => *view,
            other => panic!("not a flat view: {other:?}"),
        }
    }

    #[test]
    fn a_servers_view_says_whose_it_is_and_is_searched_here() {
        let fake = Fake::new("server-view");
        let (mut remote, server) = (Remote::default(), name("sam@server"));
        let first = remote.view(&server, fake.tools(), Asked::default());
        assert_eq!(first.band.len(), 2, "{:?}", first.band);
        let view = flat_of(first);
        assert!(view.context.words.contains("sam@server"));
        assert!(view.status.host.contains("sam@server"));
        let token = view.rows.iter().find(|row| row.name == "GH_TOKEN".into());
        assert_eq!(token.unwrap().setting.value, Value::Masked);

        let search = Asked {
            filter: Some("gh_tok".to_string()),
            ..Asked::default()
        };
        let view = flat_of(remote.view(&server, fake.tools(), search));
        assert_eq!(view.rows.iter().filter(|row| row.matches).count(), 1);
        let files = remote
            .files(&server, fake.tools(), AskedFiles::default())
            .unwrap();
        assert!(!files.groups.is_empty());
        remote
            .files(&server, fake.tools(), AskedFiles::default())
            .unwrap();
        // The search and the second look at the files asked the server nothing.
        assert_eq!(fake.asked(), ["show --terminal --json", "files --json"]);

        let reveal = Asked {
            reveal: vec!["GH_TOKEN".into()],
            ..Asked::default()
        };
        remote.view(&server, fake.tools(), reveal);
        assert_eq!(
            fake.asked()[2],
            "show --terminal --json --reveal-name GH_TOKEN"
        );
    }

    #[test]
    fn a_lost_connection_is_made_again_and_another_server_starts_afresh() {
        let fake = Fake::new("server-lost");
        let mut remote = Remote::default();
        flat_of(remote.view(&name("one"), fake.tools(), Asked::default()));
        for socket in std::fs::read_dir(fake.0.join("sockets")).unwrap() {
            std::fs::remove_file(socket.unwrap().path()).unwrap();
        }
        let refresh = Asked {
            refresh: true,
            ..Asked::default()
        };
        let view = flat_of(remote.view(&name("one"), fake.tools(), refresh.clone()));
        assert!(view.rows.iter().all(|row| row.change.is_some()));
        // A search keeps what the refresh marked.
        let view = flat_of(remote.view(&name("one"), fake.tools(), Asked::default()));
        assert!(view.rows.iter().all(|row| row.change.is_some()));
        // Nothing to compare another server with.
        let view = flat_of(remote.view(&name("two"), fake.tools(), refresh));
        assert!(view.rows.iter().all(|row| row.change.is_none()));
    }

    #[test]
    fn trouble_is_said_in_place_of_the_view() {
        let fake = Fake::new("server-trouble");
        std::fs::write(fake.0.join("password"), "wrong").unwrap();
        let answered = Remote::default().view(&name("server"), fake.tools(), Asked::default());
        assert!(answered.band.is_empty());
        let Shown::Trouble(view) = answered.shown else {
            panic!("a wrong password got in");
        };
        assert!(view.words[0].contains("password") && !view.agree);
    }

    #[test]
    fn a_list_that_cant_be_read_is_never_written_over() {
        let fake = Fake::new("server-list-broken");
        let file = fake.0.join("servers.json");
        let broken = r#"{"servers":["sam@server",]}"#;
        std::fs::write(&file, broken).unwrap();
        let why = add(&file, "other").unwrap_err();
        assert!(why.contains("servers.json"), "{why}");
        assert!(remove(&file, "sam@server").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), broken);
    }

    #[test]
    fn the_list_keeps_names_once_and_only_names() {
        let fake = Fake::new("server-list");
        let file = fake.0.join("config/servers.json");
        assert_eq!(list(&file), Ok(vec![]));
        add(&file, " sam@server ").unwrap();
        add(&file, "sam@server").unwrap();
        add(&file, "other").unwrap();
        assert!(add(&file, "-oProxyCommand=x").is_err());
        assert_eq!(list(&file), Ok(vec![name("sam@server"), name("other")]));
        remove(&file, "sam@server").unwrap();
        assert_eq!(list(&file), Ok(vec![name("other")]));
        std::fs::write(&file, r#"{"servers":["-bad","good"]}"#).unwrap();
        assert_eq!(list(&file), Ok(vec![name("good")]));
    }
}
