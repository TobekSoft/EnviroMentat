//! Logging in, copying the CLI and asking it, with a stand-in for `ssh` that runs the
//! "server's" commands here, in a made-up home folder (spec §13).

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use enviromentat_collect_remote::{Asked, Connection, Tools};
use enviromentat_core::server::{ServerName, Trouble};

/// What a made-up server is like, in a folder of its own, removed when dropped.
struct Server(PathBuf);

impl Server {
    /// Known, and takes the password "right" (which the user types) or a key.
    fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("enviromentat-remote-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("home")).unwrap();
        Server(folder)
            .with("known", "")
            .with("methods", "publickey,password")
            .with("password", "right")
    }

    fn with(self, file: &str, text: &str) -> Self {
        fs::write(self.0.join(file), text).unwrap();
        self
    }

    fn without(self, file: &str) -> Self {
        fs::remove_file(self.0.join(file)).unwrap();
        self
    }

    fn tools(&self) -> Tools {
        let stand_in = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stand-in");
        Tools {
            ssh: stand_in.join("ssh"),
            askpass: Some(stand_in.join("askpass")),
            program: stand_in.join("program"),
            folder: self.0.join("sockets"),
        }
    }

    fn open(&self) -> Result<Connection, Trouble> {
        self.open_with(self.tools(), false)
    }

    fn open_with(&self, tools: Tools, accept_new: bool) -> Result<Connection, Trouble> {
        Connection::open(ServerName::parse("sam@server").unwrap(), tools, accept_new)
    }

    fn log(&self) -> Vec<String> {
        let log = fs::read_to_string(self.0.join("log")).unwrap_or_default();
        log.lines().map(str::to_string).collect()
    }

    fn copy(&self) -> PathBuf {
        self.0.join("home/.cache/enviromentat/enviromentat")
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn answer(connection: &Connection, asked: Asked, reveal: &[&str]) -> String {
    let reveal: Vec<_> = reveal.iter().map(|name| (*name).into()).collect();
    String::from_utf8(connection.view(asked, &reveal).unwrap()).unwrap()
}

#[test]
fn a_password_is_enough_and_is_asked_for_once() {
    let server = Server::new("password");
    let connection = server.open().unwrap();
    assert!(connection.copied);
    assert_eq!(
        answer(&connection, Asked::Flat, &["GH_TOKEN"]),
        "asked: show --terminal --json --reveal-name GH_TOKEN\n"
    );
    assert_eq!(
        answer(&connection, Asked::Files, &[]),
        "asked: files --json\n"
    );
    drop(connection);
    let log = server.log();
    assert_eq!(log[..2], ["silent", "password"]);
    assert_eq!(log.iter().filter(|line| *line == "password").count(), 1);
    // Closed when it's dropped, and nothing left behind here.
    assert_eq!(log.last().unwrap(), "exit");
    assert_eq!(fs::read_dir(server.0.join("sockets")).unwrap().count(), 0);
}

#[test]
fn a_key_that_works_asks_nothing() {
    let server = Server::new("key").with("key", "");
    server.open().unwrap();
    assert!(!server.log().contains(&"password".to_string()));
}

#[test]
fn a_passphrase_is_asked_for_only_when_the_server_takes_no_password() {
    let server = Server::new("passphrase").with("methods", "publickey");
    server.open().unwrap();
    assert_eq!(server.log()[..2], ["silent", "passphrase"]);
}

#[test]
fn too_many_keys_still_leave_the_password() {
    let server = Server::new("many-keys").with("many-keys", "");
    server.open().unwrap();
    assert_eq!(server.log()[..2], ["silent", "password"]);
}

#[test]
fn the_program_is_copied_only_when_it_differs() {
    let server = Server::new("copy");
    assert!(server.open().unwrap().copied);
    let mode = fs::metadata(server.copy()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    assert!(!server.open().unwrap().copied);
    // An older one there: replaced, whole.
    fs::write(server.copy(), "old").unwrap();
    assert!(server.open().unwrap().copied);
    assert_eq!(
        fs::read(server.copy()).unwrap(),
        fs::read(server.tools().program).unwrap()
    );
    let folder = server.copy().parent().unwrap().to_path_buf();
    assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
}

#[test]
fn only_plain_names_are_put_in_the_command() {
    let server = Server::new("names");
    let connection = server.open().unwrap();
    assert_eq!(
        answer(&connection, Asked::Flat, &["A;touch x", "$(x)", "B"]),
        "asked: show --terminal --json --reveal-name B\n"
    );
}

#[test]
fn each_way_it_fails_is_told_apart() {
    let refused = Server::new("wrong").with("password", "wrong");
    assert_eq!(refused.open().unwrap_err(), Trouble::LoginRefused);

    let server = Server::new("no-askpass");
    let tools = Tools {
        askpass: None,
        ..server.tools()
    };
    assert_eq!(
        server.open_with(tools, false).unwrap_err(),
        Trouble::NoPasswordWindow
    );

    let down = Server::new("down").with("down", "");
    assert!(
        matches!(down.open().unwrap_err(), Trouble::NoAnswer(said) if said.contains("refused"))
    );

    let changed = Server::new("changed").with("changed", "");
    assert!(matches!(
        changed.open().unwrap_err(),
        Trouble::KeyChanged(_)
    ));

    let server = Server::new("no-program");
    let tools = Tools {
        program: server.0.join("nothing"),
        ..server.tools()
    };
    assert_eq!(
        server.open_with(tools, false).unwrap_err(),
        Trouble::NoProgramHere
    );

    // A file where the folder should be.
    let full = Server::new("not-copied").with("home/.cache", "");
    assert!(matches!(full.open().unwrap_err(), Trouble::NotCopied(_)));

    let lost = Server::new("lost");
    let connection = lost.open().unwrap();
    for socket in fs::read_dir(lost.0.join("sockets")).unwrap() {
        fs::remove_file(socket.unwrap().path()).unwrap();
    }
    assert!(matches!(
        connection.view(Asked::Flat, &[]),
        Err(Trouble::NoAnswer(_))
    ));
}

#[test]
fn a_new_server_is_agreed_to_first() {
    let server = Server::new("new").without("known");
    let fingerprint = Some("ssh-ed25519 SHA256:made-up".to_string());
    assert_eq!(
        server.open().unwrap_err(),
        Trouble::NewServer { fingerprint }
    );
    // No password was asked for before that.
    assert!(!server.log().contains(&"password".to_string()));
    server.open_with(server.tools(), true).unwrap();
    server.open().unwrap();
}
