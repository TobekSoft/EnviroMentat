//! Prints and exports snapshots (text, JSON); also the development harness (spec §4).

mod files;
mod flat;
mod how_to;
mod manifest;
mod text;

use std::ffi::OsString;
use std::io::{self, Write};
use std::os::unix::ffi::OsStringExt as _;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Context as _;
use clap::{Args, Parser, Subcommand};
use enviromentat_core::RawText;
use enviromentat_core::how_to::Action;
use enviromentat_core::masking;
use enviromentat_core::model::{NotSupported, Pid};
use enviromentat_view::Reveal;

/// Shows environment variables as a chosen context sees them.
#[derive(Parser)]
#[command(name = "enviromentat", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print the settings a context sees.
    Show(ShowArgs),
    /// List the startup files, by who reads them, and what each one sets.
    Files(FilesArgs),
    /// Say how to set a variable, or add a folder to PATH, so that it lasts.
    ///
    /// Use this when instructions tell you to set a variable or add a folder to PATH, and you
    /// want it to last. It says which file to edit, what to write and when it applies; it
    /// changes nothing itself.
    ///
    /// Example, for a tool unpacked in ~/tools whose commands aren't found:
    ///
    ///     enviromentat how-to add PATH ~/tools/bin
    #[command(subcommand, verbatim_doc_comment)]
    HowTo(HowToCommand),
    /// Work with platform manifests (for people adding a distro).
    #[command(subcommand)]
    Manifest(ManifestCommand),
}

#[derive(Subcommand)]
enum HowToCommand {
    /// How to add a folder to a list such as PATH, so the commands in it are found.
    ///
    /// The folder goes at the front, where it is looked in first.
    Add {
        /// The list, e.g. PATH.
        name: OsString,
        /// The folder, e.g. ~/tools/bin.
        folder: OsString,
        /// Add it at the end instead, where it is looked in last.
        #[arg(long)]
        end: bool,
        #[command(flatten)]
        options: HowToOptions,
    },
    /// How to give a setting a value.
    Set {
        /// The setting and its value, e.g. JAVA_HOME=/opt/jdk.
        #[arg(value_name = "NAME=VALUE")]
        assignment: OsString,
        #[command(flatten)]
        options: HowToOptions,
    },
    /// How to remove a setting.
    Unset {
        /// The setting, e.g. JAVA_HOME.
        name: OsString,
        #[command(flatten)]
        options: HowToOptions,
    },
}

#[derive(Args)]
struct HowToOptions {
    /// Print the view as JSON instead of text: the stable form, for scripts.
    #[arg(long)]
    json: bool,
    /// Show the whole line when the value may be secret, instead of masking the value.
    #[arg(long)]
    reveal: bool,
    /// Read the files under this folder instead of `/` (for tests).
    #[arg(long, hide = true, value_name = "DIR")]
    root: Option<PathBuf>,
    /// Use this home folder instead of the current user's (for tests).
    #[arg(long, hide = true, value_name = "DIR")]
    home: Option<PathBuf>,
}

#[derive(Subcommand)]
enum ManifestCommand {
    /// Read a manifest as the built-in ones are read, and list its problems; with
    /// --fixtures, also check its claims against them and show what it would read.
    Check {
        /// The manifest, e.g. platforms/ubuntu.xml.
        file: PathBuf,
        /// The distro's fixtures folder (the one holding `tree/`), e.g. fixtures/ubuntu.
        #[arg(long, value_name = "DIR")]
        fixtures: Option<PathBuf>,
    },
}

#[derive(Args)]
struct FilesArgs {
    /// Print the view as JSON instead of text: the stable form, for scripts.
    #[arg(long)]
    json: bool,
    /// Show the values of settings that may be secret, instead of masking them.
    #[arg(long)]
    reveal: bool,
    /// Show the value of NAME although it may be secret; the others stay masked. Can be
    /// given more than once.
    #[arg(long, value_name = "NAME", value_parser = plain_name, conflicts_with = "reveal")]
    reveal_name: Vec<String>,
    /// Read the files under this folder instead of `/` (for tests).
    #[arg(long, hide = true, value_name = "DIR")]
    root: Option<PathBuf>,
    /// Use this home folder instead of the current user's (for tests).
    #[arg(long, hide = true, value_name = "DIR")]
    home: Option<PathBuf>,
}

#[derive(Args)]
struct ShowArgs {
    /// Read the settings process PID started with, instead of this program's own.
    #[arg(long, value_name = "PID", conflicts_with = "terminal")]
    pid: Option<Pid>,
    /// Show what the startup files set, and where each setting comes from, with the
    /// problems found, instead of this program's own settings.
    #[arg(long)]
    terminal: bool,
    /// With --terminal: list only the settings whose name or shown value holds TEXT
    /// (ignoring case).
    #[arg(long, value_name = "TEXT", requires = "terminal")]
    filter: Option<String>,
    /// With --terminal: mark what changed since FILE, a view saved earlier with
    /// `show --terminal --json`.
    #[arg(long, value_name = "FILE", requires = "terminal")]
    since: Option<PathBuf>,
    /// Read the files under this folder instead of / (for tests).
    #[arg(long, hide = true, value_name = "DIR", requires = "terminal")]
    root: Option<PathBuf>,
    /// Use this home folder instead of the current user's (for tests).
    #[arg(long, hide = true, value_name = "DIR", requires = "terminal")]
    home: Option<PathBuf>,
    /// Print JSON instead of text.
    #[arg(long)]
    json: bool,
    /// Show the values of settings that may be secret, instead of masking them.
    #[arg(long)]
    reveal: bool,
    /// Show the value of NAME although it may be secret; the others stay masked. Can be
    /// given more than once.
    #[arg(long, value_name = "NAME", value_parser = plain_name, conflicts_with = "reveal", requires = "terminal")]
    reveal_name: Vec<String>,
}

fn main() -> ExitCode {
    // `parse` prints help or a usage error and exits by itself when it must.
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Show(args) => show(&args),
        Command::Files(args) => list_files(&args),
        Command::HowTo(command) => how_to(command),
        Command::Manifest(ManifestCommand::Check { file, fixtures }) => {
            manifest::check(&file, fixtures.as_deref())
        }
    };
    match result {
        Ok(code) => code,
        // Output piped into something that stopped reading (`| head`): not an error.
        Err(error) if is_broken_pipe(&error) => ExitCode::SUCCESS,
        Err(error) => {
            // `{:#}` prints the error with its causes on one line: "a: b: c".
            eprintln!("enviromentat: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// A `--reveal-name`: letters, digits and `_`, as startup files can set. Nothing else, since
/// a shell on a server reads the command that carries it (spec §7.4).
fn plain_name(name: &str) -> Result<String, String> {
    if enviromentat_core::startup::word::is_name(name.as_bytes()) {
        Ok(name.to_string())
    } else {
        Err("a name is letters, digits and `_`, not starting with a digit".to_string())
    }
}

/// The values `--reveal` and `--reveal-name` let a view hold.
fn revealed(all: bool, names: &[String]) -> Reveal {
    if all {
        Reveal::All
    } else {
        Reveal::Names(names.iter().map(|name| name.as_str().into()).collect())
    }
}

/// The exit code when no platform manifest matches this system (spec §12): nothing was
/// read, and the not-supported view was printed instead.
const NOT_SUPPORTED: u8 = 3;

fn show(args: &ShowArgs) -> anyhow::Result<ExitCode> {
    if args.terminal {
        return show_terminal(args);
    }
    let snapshot = match args.pid {
        Some(pid) => enviromentat_collect_local::process_environment(pid)?,
        None => enviromentat_collect_local::own_environment(),
    };
    // Masked once, here, for every format: what leaves the program is masked unless
    // asked otherwise (spec §2.4).
    let snapshot = if args.reveal {
        snapshot
    } else {
        masking::masked(snapshot)
    };

    // Locking stdout once avoids re-locking on every line; the lock is released when
    // `out` goes out of scope.
    let mut out = io::stdout().lock();
    if args.json {
        serde_json::to_writer_pretty(&mut out, &snapshot).context("writing JSON")?;
        writeln!(out)?;
    } else {
        // The system's time zone, as /etc/localtime (or TZ) sets it; UTC if it can't
        // be worked out (the "Captured" line names the zone either way).
        let zone = jiff::tz::TimeZone::try_system().unwrap_or(jiff::tz::TimeZone::UTC);
        text::write(&mut out, &snapshot, args.reveal, &zone)?;
    }
    out.flush()?;
    Ok(ExitCode::SUCCESS)
}

/// Where the startup files are: this machine and the user's home folder, or the
/// folders given for tests; or, when no platform manifest matches the system there, what
/// was found (spec §12). The outer `Result` is for a failure, the inner one isn't.
fn places(
    root: Option<&PathBuf>,
    home: Option<&PathBuf>,
) -> anyhow::Result<Result<enviromentat_collect_local::startup::Places, NotSupported>> {
    let home = match home {
        Some(home) => home.clone(),
        None => std::env::home_dir().context("finding the home folder")?,
    };
    use enviromentat_collect_local::startup::Places;
    // A made-up tree never asks this machine's user manager (spec §7.1).
    Ok(match root {
        Some(root) => Places::fake(root.clone(), home),
        None => Places::this_machine(home),
    })
}

/// `show --terminal`: the flat view of what the startup files set.
fn show_terminal(args: &ShowArgs) -> anyhow::Result<ExitCode> {
    use enviromentat_core::model::{Context, Host, Source, UserMode};
    use enviromentat_view::flat::{self, NotAPreviousView, Request};

    let places = match places(args.root.as_ref(), args.home.as_ref())? {
        Ok(places) => places,
        Err(refused) => return not_supported(&refused, args.json),
    };
    let request = Request {
        context: Context {
            host: Host::Local,
            user: UserMode::Current,
            source: Source::Terminal,
        },
        reveal: revealed(args.reveal, &args.reveal_name),
        filter: args.filter.clone(),
    };
    // The session type is the one fact the status line takes from this program's own
    // environment: it says what kind of session the program runs in.
    let session_type = std::env::var_os("XDG_SESSION_TYPE");
    let view = flat::flat(&places, session_type.as_deref(), &request)
        .map_err(|_| anyhow::anyhow!("this context isn't supported yet"))?;
    let view = match &args.since {
        None => view,
        Some(file) => {
            let json = std::fs::read_to_string(file)
                .with_context(|| format!("reading {}", file.display()))?;
            let previous = flat::read_previous(&json).map_err(|why| {
                let why = match why {
                    NotAPreviousView::Unreadable(error) => format!("not a saved view ({error})"),
                    NotAPreviousView::WrongView(view) => {
                        format!("a saved `{view}` view, not `show --terminal --json`'s")
                    }
                    NotAPreviousView::UnknownFormat(format) => {
                        format!("saved in format {format}, which this version doesn't know")
                    }
                    NotAPreviousView::OtherContext => "a saved view of another context".to_string(),
                };
                anyhow::anyhow!("{} is {why}", file.display())
            })?;
            flat::refresh(&previous, view).map_err(|_| {
                anyhow::anyhow!("{} is a saved view of another context", file.display())
            })?
        }
    };

    let mut out = io::stdout().lock();
    if args.json {
        serde_json::to_writer_pretty(&mut out, &view).context("writing JSON")?;
        writeln!(out)?;
    } else {
        let zone = jiff::tz::TimeZone::try_system().unwrap_or(jiff::tz::TimeZone::UTC);
        crate::flat::write(&mut out, &view, &zone)?;
    }
    out.flush()?;
    Ok(ExitCode::SUCCESS)
}

fn list_files(args: &FilesArgs) -> anyhow::Result<ExitCode> {
    let places = match places(args.root.as_ref(), args.home.as_ref())? {
        Ok(places) => places,
        Err(refused) => return not_supported(&refused, args.json),
    };
    let reveal = revealed(args.reveal, &args.reveal_name);
    let view = enviromentat_view::files::startup_files(&places, &reveal);

    let mut out = io::stdout().lock();
    if args.json {
        serde_json::to_writer_pretty(&mut out, &view).context("writing JSON")?;
        writeln!(out)?;
    } else {
        files::write(&mut out, &view)?;
    }
    out.flush()?;
    Ok(ExitCode::SUCCESS)
}

/// `how-to`: what to write to change a setting. Fails, saying why, when there is no line
/// for what was asked.
fn how_to(command: HowToCommand) -> anyhow::Result<ExitCode> {
    let raw = |text: OsString| RawText::from(text.into_vec());
    let (action, options) = match command {
        HowToCommand::Set {
            assignment,
            options,
        } => {
            let bytes = assignment.into_vec();
            // Not repeating what was typed: it could be a secret on its own.
            let equals = bytes.iter().position(|&b| b == b'=').context(
                "write the setting and its value with a `=` between them, e.g. JAVA_HOME=/opt/jdk",
            )?;
            let action = Action::Set {
                name: RawText::from(&bytes[..equals]),
                value: RawText::from(&bytes[equals + 1..]),
            };
            (action, options)
        }
        HowToCommand::Unset { name, options } => (Action::Unset { name: raw(name) }, options),
        HowToCommand::Add {
            name,
            folder,
            end,
            options,
        } => {
            let action = Action::Add {
                name: raw(name),
                folder: raw(folder),
                at_end: end,
            };
            (action, options)
        }
    };
    let places = match places(options.root.as_ref(), options.home.as_ref())? {
        Ok(places) => places,
        Err(refused) => return not_supported(&refused, options.json),
    };
    let reveal = if options.reveal {
        Reveal::All
    } else {
        Reveal::None
    };
    let view = enviromentat_view::how_to::how_to(&places, &action, &reveal);

    let mut out = io::stdout().lock();
    if options.json {
        serde_json::to_writer_pretty(&mut out, &view).context("writing JSON")?;
        writeln!(out)?;
    } else {
        crate::how_to::write(&mut out, &view)?;
    }
    out.flush()?;
    Ok(if view.refused.is_some() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

/// Prints why nothing is shown (text, or the view as JSON) and gives the exit code for it.
fn not_supported(refused: &NotSupported, json: bool) -> anyhow::Result<ExitCode> {
    let view = enviromentat_view::not_supported::not_supported(refused);
    let mut out = io::stdout().lock();
    if json {
        serde_json::to_writer_pretty(&mut out, &view).context("writing JSON")?;
        writeln!(out)?;
    } else {
        for paragraph in &view.words {
            writeln!(out, "{paragraph}")?;
        }
    }
    out.flush()?;
    Ok(ExitCode::from(NOT_SUPPORTED))
}

/// Whether the error, or any cause behind it, is a write to a closed pipe.
fn is_broken_pipe(error: &anyhow::Error) -> bool {
    // `chain` walks the error and its causes; `downcast_ref` checks whether one is an
    // `io::Error` (serde_json wraps its own, so it is checked too).
    error.chain().any(|cause| {
        let io_kind = cause
            .downcast_ref::<io::Error>()
            .map(io::Error::kind)
            .or_else(|| {
                cause
                    .downcast_ref::<serde_json::Error>()
                    .and_then(serde_json::Error::io_error_kind)
            });
        io_kind == Some(io::ErrorKind::BrokenPipe)
    })
}
