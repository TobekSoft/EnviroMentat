//! A server's settings, asked of the CLI there through the system `ssh` (spec §7.4). This
//! crate logs in, keeps the CLI's copy on the server the same as the one here, and brings
//! back its JSON, unread. It writes nothing else there, and never sees a password: `ssh`
//! asks for it in a window of its own.

mod run;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use enviromentat_core::RawText;
use enviromentat_core::server::{ServerName, Trouble};
use enviromentat_core::startup::word;

use run::{Ended, run};

/// The programs and folder used, so that tests can put stand-ins in their place.
#[derive(Debug, Clone)]
pub struct Tools {
    pub ssh: PathBuf,
    /// Asks for a password in a window (`SSH_ASKPASS`), if there is one.
    pub askpass: Option<PathBuf>,
    /// The CLI to copy to the server.
    pub program: PathBuf,
    /// Only this user's: holds the connection's socket and `ssh`'s messages.
    pub folder: PathBuf,
}

impl Tools {
    /// The system's own. `beside`: the running program, which has the CLI beside it;
    /// `folder`: one only this user can open.
    pub fn system(beside: &Path, folder: PathBuf) -> Self {
        let askpass = std::env::var_os("SSH_ASKPASS")
            .map(PathBuf::from)
            .into_iter()
            .chain([PathBuf::from("/usr/bin/ssh-askpass")])
            .find(|path| path.is_file());
        Tools {
            ssh: "ssh".into(),
            askpass,
            program: beside.with_file_name("enviromentat"),
            folder,
        }
    }
}

/// Which view to ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Flat,
    Files,
}

/// How long one answer may take. Lost connections are noticed sooner, by `ssh`.
const ANSWER: Duration = Duration::from_secs(60);
/// How long the user has to type a password.
const TYPING: Duration = Duration::from_secs(300);
/// Printed before every answer: a startup file that prints something comes before it.
const MARK: &str = "--enviromentat--";

/// A connection to a server, open until it's dropped.
#[derive(Debug)]
pub struct Connection {
    server: ServerName,
    tools: Tools,
    socket: PathBuf,
    /// The CLI was copied there by this connection.
    pub copied: bool,
}

impl Connection {
    /// Logs in, and makes sure the CLI there is the one here. Waits for the user when `ssh`
    /// has to ask for a password. `accept_new`: the user agreed to a server never connected
    /// to before.
    pub fn open(server: ServerName, tools: Tools, accept_new: bool) -> Result<Self, Trouble> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        run::private_folder(&tools.folder).map_err(|e| Trouble::NoAnswer(e.to_string()))?;
        let socket = tools
            .folder
            .join(format!("{}-{number}", std::process::id()));
        // Made before logging in, so that a failure on the way closes what was opened (Drop).
        let mut connection = Connection {
            server,
            tools,
            socket,
            copied: false,
        };
        connection.log_in(accept_new)?;
        connection.bring_program()?;
        Ok(connection)
    }

    pub fn server(&self) -> &ServerName {
        &self.server
    }

    /// The view's JSON, or the not-supported view's: the server says which. Of the values
    /// that may be secret, only those of `reveal` leave the server.
    pub fn view(&self, asked: Asked, reveal: &[RawText]) -> Result<Vec<u8>, Trouble> {
        let mut command = format!("{PROGRAM} ");
        command.push_str(match asked {
            Asked::Flat => "show --terminal --json",
            Asked::Files => "files --json",
        });
        for name in reveal {
            // Only plain names: a shell there reads this. Others stay masked.
            if word::is_name(name.as_bytes()) {
                command.push_str(" --reveal-name ");
                command.push_str(&name.to_string_lossy());
            }
        }
        let ended = self.ask(&command, None)?;
        match ended.code {
            // 3: the distro there isn't supported, said as a view too.
            Some(0 | 3) => Ok(ended.out),
            _ => Err(Trouble::DoesNotRun(ended.said)),
        }
    }

    /// Tries without asking anything first, then with the server's password. A key that
    /// needs its passphrase is asked for only by a server that takes no password: the user
    /// is never sent to mend a key (spec §7.4).
    fn log_in(&self, accept_new: bool) -> Result<(), Trouble> {
        let host_key = if accept_new {
            "StrictHostKeyChecking=accept-new"
        } else {
            "StrictHostKeyChecking=yes"
        };
        let silent = self.try_login(&[host_key, "BatchMode=yes"], ANSWER)?;
        if silent.code == Some(0) {
            return Ok(());
        }
        // With many keys loaded, the server may hang up before a password's turn comes.
        let methods = match refused_methods(&silent.said) {
            None if too_many_tries(&silent.said) => Some("password"),
            methods => methods,
        };
        let Some(methods) = methods else {
            return Err(self.why_no_connection(&silent.said));
        };
        if self.tools.askpass.is_none() {
            return Err(Trouble::NoPasswordWindow);
        }
        let takes_password =
            methods.contains("password") || methods.contains("keyboard-interactive");
        let keys = if takes_password {
            "PubkeyAuthentication=no"
        } else {
            "PubkeyAuthentication=yes"
        };
        // One window: a wrong password is said in ours, with a way to try again.
        let asking = [host_key, keys, "NumberOfPasswordPrompts=1"];
        let asked = self.try_login(&asking, TYPING)?;
        match asked.code {
            Some(0) => Ok(()),
            _ if refused_methods(&asked.said).is_some() || too_many_tries(&asked.said) => {
                Err(Trouble::LoginRefused)
            }
            _ => Err(self.why_no_connection(&asked.said)),
        }
    }

    fn try_login(&self, options: &[&str], limit: Duration) -> Result<Ended, Trouble> {
        let mut command = self.ssh();
        // The connection stays for the requests that follow; it ends by itself after an
        // idle hour should this program be killed.
        for option in ["ControlMaster=yes", "ControlPersist=3600"] {
            command.args(["-o", option]);
        }
        for option in options {
            command.args(["-o", option]);
        }
        command.args(["--", self.server.as_str(), "true"]);
        run(command, None, false, limit, &self.said_file())
    }

    /// What `ssh` said, when it didn't get as far as a login.
    fn why_no_connection(&self, said: &str) -> Trouble {
        if said.contains("IDENTIFICATION HAS CHANGED") {
            return Trouble::KeyChanged(said.to_string());
        }
        if said.contains("host key is known") || said.contains("Host key verification failed") {
            return Trouble::NewServer {
                fingerprint: self.fingerprint(),
            };
        }
        Trouble::NoAnswer(said.to_string())
    }

    /// The fingerprint of the key the server shows. `ssh` prints it only when it's asked to
    /// say what it does.
    fn fingerprint(&self) -> Option<String> {
        let mut command = self.ssh();
        // The first value given for an option counts, so this is put before the others.
        for option in ["StrictHostKeyChecking=yes", "BatchMode=yes"] {
            command.args(["-o", option]);
        }
        command.args(["-v", "--", self.server.as_str(), "true"]);
        let ended = run(command, None, false, ANSWER, &self.said_file()).ok()?;
        let line = ended
            .said
            .lines()
            .find_map(|line| line.split_once("Server host key: "))?;
        Some(line.1.trim().to_string())
    }

    /// Copies the CLI to the server unless the one there is the same.
    fn bring_program(&mut self) -> Result<(), Trouble> {
        let here = std::env::consts::ARCH;
        let sum = self.sum_here()?;
        let there = self.ask(
            &format!("uname -m; if [ -f {PROGRAM} ]; then sha256sum < {PROGRAM}; fi"),
            None,
        )?;
        let there = String::from_utf8_lossy(&there.out).into_owned();
        let mut lines = there.lines();
        let machine = lines.next().unwrap_or_default().trim();
        if machine != here {
            return Err(Trouble::OtherProcessor {
                there: machine.to_string(),
                here: here.to_string(),
            });
        }
        if lines.next().and_then(first_word) == Some(sum.as_str()) {
            return Ok(());
        }
        // Whole or not at all: written beside, then renamed.
        let copy = format!(
            "umask 077; d=\"$HOME/.cache/enviromentat\"; n=\"$d/new.$$\"; \
             mkdir -p \"$d\" && cat > \"$n\" && chmod 700 \"$n\" && mv -f \"$n\" {PROGRAM} \
             || {{ rm -f \"$n\"; exit 1; }}"
        );
        let copied = self.ask(&copy, Some(&self.tools.program))?;
        if copied.code != Some(0) {
            return Err(Trouble::NotCopied(copied.said));
        }
        let starts = self.ask(&format!("{PROGRAM} --version"), None)?;
        if starts.code != Some(0) {
            return Err(Trouble::DoesNotRun(starts.said));
        }
        self.copied = true;
        Ok(())
    }

    /// The checksum of the CLI here, by the same program that makes the one there.
    fn sum_here(&self) -> Result<String, Trouble> {
        let output = Command::new("sha256sum")
            .stdin(std::fs::File::open(&self.tools.program).map_err(|_| Trouble::NoProgramHere)?)
            .output()
            .map_err(|error| Trouble::NotCopied(error.to_string()))?;
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        first_word(&text)
            .map(str::to_string)
            .ok_or(Trouble::NoProgramHere)
    }

    /// Runs `script` in a plain `sh` on the server, over the open connection, with the file
    /// `input` as its input. What the login itself prints is left out of the answer.
    fn ask(&self, script: &str, input: Option<&Path>) -> Result<Ended, Trouble> {
        let mut command = self.ssh();
        // Never a new login: if the connection is gone, that is said instead.
        command.args(["-o", "ControlMaster=no", "-o", "BatchMode=yes"]);
        debug_assert!(!script.contains('\''), "the script is put in single quotes");
        command.args(["--", self.server.as_str()]);
        command.arg(format!("exec sh -c 'echo {MARK}; {script}'"));
        let mut ended = run(command, input, true, ANSWER, &self.said_file())?;
        // `ssh`'s own code for its own trouble.
        if ended.code == Some(255) {
            return Err(Trouble::NoAnswer(ended.said));
        }
        let mark = format!("{MARK}\n");
        let start = ended
            .out
            .windows(mark.len())
            .position(|window| window == mark.as_bytes())
            .ok_or_else(|| Trouble::NotUnderstood(ended.said.clone()))?;
        ended.out.drain(..start + mark.len());
        Ok(ended)
    }

    /// `ssh` with what every call needs. The user's own config still says where a name leads.
    fn ssh(&self) -> Command {
        let mut command = Command::new(&self.tools.ssh);
        let mut path = OsString::from("ControlPath=");
        path.push(&self.socket);
        command.arg("-o").arg(path);
        for option in [
            "ConnectTimeout=15",
            "ServerAliveInterval=15",
            "ServerAliveCountMax=3",
            "LogLevel=ERROR",
            // Nothing beyond this one command, whatever the config adds for a terminal.
            "RemoteCommand=none",
            "RequestTTY=no",
            "ClearAllForwardings=yes",
            "ForwardAgent=no",
            "ForwardX11=no",
        ] {
            command.args(["-o", option]);
        }
        if let Some(askpass) = &self.tools.askpass {
            command.env("SSH_ASKPASS", askpass);
            command.env("SSH_ASKPASS_REQUIRE", "force");
        }
        command
    }

    fn said_file(&self) -> PathBuf {
        self.socket.with_extension("said")
    }
}

impl Drop for Connection {
    /// Closes the connection. Nobody to tell if that fails: it ends by itself when idle.
    fn drop(&mut self) {
        let mut command = self.ssh();
        command.args(["-O", "exit", "--", self.server.as_str()]);
        let _ = run(
            command,
            None,
            false,
            Duration::from_secs(5),
            &self.said_file(),
        );
        let _ = std::fs::remove_file(self.said_file());
    }
}

/// The copy on the server, as a shell there reads it.
const PROGRAM: &str = "\"$HOME/.cache/enviromentat/enviromentat\"";

/// What a server would have taken, from "Permission denied (publickey,password)."; `None`
/// when that isn't why `ssh` ended.
fn refused_methods(said: &str) -> Option<&str> {
    let (_, rest) = said.rsplit_once("Permission denied (")?;
    rest.split_once(')').map(|(methods, _)| methods)
}

/// Whether the server hung up because too many keys or passwords were tried.
fn too_many_tries(said: &str) -> bool {
    said.contains("Too many authentication failures")
}

fn first_word(line: &str) -> Option<&str> {
    line.split_whitespace().next()
}
