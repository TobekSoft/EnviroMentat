//! The plain-text form of a snapshot: a heading, the notes, then `NAME=value` lines
//! sorted by name.

use std::io::{self, Write};

use std::time::SystemTime;

use enviromentat_core::model::{Context, Host, Snapshot, Source, UserMode};
use jiff::Timestamp;
use jiff::tz::TimeZone;

/// Writes `snapshot` as text, with its capture time in `zone` (the system's time zone,
/// or a fixed one in tests). `revealed` only decides whether to add the hint about
/// `--reveal`: masking itself has already been done by the caller.
pub fn write(
    out: &mut impl Write,
    snapshot: &Snapshot,
    revealed: bool,
    zone: &TimeZone,
) -> io::Result<()> {
    writeln!(out, "{}", heading(&snapshot.context))?;
    writeln!(out, "Captured {}", local_time(snapshot.captured_at, zone))?;
    for note in &snapshot.notes {
        writeln!(out, "Note: {}", escape(&enviromentat_words::note(note)))?;
    }
    writeln!(out)?;

    // Sorting references, not the variables themselves: nothing is copied.
    let mut vars: Vec<_> = snapshot.vars.iter().collect();
    vars.sort_by(|a, b| a.name.cmp(&b.name));
    for var in vars {
        let name = escape(&var.name.to_string_lossy());
        match var.resolved() {
            Some(value) => writeln!(out, "{name}={}", escape(&value.to_string_lossy()))?,
            None => writeln!(out, "{name} (unset)")?,
        }
    }

    if !revealed && snapshot.vars.iter().any(|var| var.sensitive) {
        writeln!(out)?;
        writeln!(out, "Use --reveal to show the masked values.")?;
    }
    Ok(())
}

/// A time as the date and time in `zone`, with the zone, e.g. "2026-12-11 19:42:05 GMT".
fn local_time(time: SystemTime, zone: &TimeZone) -> String {
    // Fails only for a time outside jiff's range (years -9999 to 9999), which a capture
    // time can't be; say so rather than panic.
    match Timestamp::try_from(time) {
        Ok(timestamp) => timestamp
            .to_zoned_datetime(zone.clone())
            .strftime("%Y-%m-%d %H:%M:%S %Z")
            .to_string(),
        Err(_) => "at an unknown time".to_string(),
    }
}

/// One line saying whose view this is: "Process 4242 · current user · this machine".
fn heading(context: &Context) -> String {
    let source = match &context.source {
        Source::Terminal => "Terminal".to_string(),
        Source::Desktop => "Desktop apps".to_string(),
        Source::Process(pid) if *pid == std::process::id() => {
            format!("Process {pid} (this program)")
        }
        Source::Process(pid) => format!("Process {pid}"),
        Source::Project(folder) => format!("Project {}", escape(&folder.to_string_lossy())),
    };
    let user = match &context.user {
        UserMode::Current => "current user".to_string(),
        UserMode::Administrator => "administrator".to_string(),
        UserMode::Other(name) => format!("user {}", escape(name)),
    };
    let host = match &context.host {
        Host::Local => "this machine".to_string(),
        Host::Ssh { alias_or_host } => escape(alias_or_host),
    };
    format!("{source} · {user} · {host}")
}

/// Shared with the GUI, so the words crate has it (spec §11: collected text is untrusted).
pub use enviromentat_words::escape;

#[cfg(test)]
mod tests {
    use super::*;
    use enviromentat_core::RawText;
    use enviromentat_core::masking::{self, MASK};
    use enviromentat_core::model::{Layer, Note, Origin, Provenance, SystemInfo, Var};
    use std::time::SystemTime;

    fn var(name: &str, value: Option<&[u8]>) -> Var {
        Var::new(
            RawText::from(name),
            vec![Layer {
                origin: Origin::ProcessInherited,
                location: None,
                via: Vec::new(),
                value: value.map(RawText::from),
                provenance: Provenance::Observed,
                doubts: vec![],
                skipped: None,
                effect: enviromentat_core::model::Effect::Replaces,
            }],
        )
    }

    fn snapshot(source: Source, vars: Vec<Var>) -> Snapshot {
        Snapshot {
            captured_at: SystemTime::UNIX_EPOCH,
            context: Context {
                host: Host::Local,
                user: UserMode::Current,
                source,
            },
            system: SystemInfo::default(),
            vars,
            notes: vec![Note::NoSettings],
        }
    }

    fn render(snapshot: &Snapshot, revealed: bool) -> String {
        let mut out = Vec::new();
        write(&mut out, snapshot, revealed, &TimeZone::UTC).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn heading_notes_then_sorted_lines() {
        let snap = snapshot(
            Source::Process(42),
            vec![var("PATH", Some(b"/bin")), var("EDITOR", Some(b"vim"))],
        );
        assert_eq!(
            render(&snap, false),
            "Process 42 · current user · this machine\n\
             Captured 1970-01-01 00:00:00 UTC\n\
             Note: This process has no settings at all. Kernel threads and processes that are exiting have none.\n\
             \n\
             EDITOR=vim\n\
             PATH=/bin\n"
        );
    }

    #[test]
    fn masked_values_show_the_mask_and_a_hint() {
        let snap = masking::masked(snapshot(
            Source::Desktop,
            vec![var("API_TOKEN", Some(b"fixture-secret"))],
        ));
        let text = render(&snap, false);
        assert!(text.contains(&format!("API_TOKEN={MASK}\n")), "{text}");
        assert!(!text.contains("fixture-secret"), "{text}");
        assert!(text.ends_with("Use --reveal to show the masked values.\n"));
    }

    #[test]
    fn revealed_values_show_with_no_hint() {
        let snap = snapshot(
            Source::Desktop,
            vec![var("API_TOKEN", Some(b"fixture-secret"))],
        );
        let text = render(&snap, true);
        assert!(text.contains("API_TOKEN=fixture-secret\n"), "{text}");
        assert!(!text.contains("--reveal"), "{text}");
    }

    #[test]
    fn an_unset_variable_says_so() {
        let snap = snapshot(Source::Terminal, vec![var("PAGER", None)]);
        assert!(render(&snap, false).contains("PAGER (unset)\n"));
    }

    #[test]
    fn control_characters_are_escaped() {
        let snap = snapshot(
            Source::Terminal,
            vec![var("ODD", Some(b"one\ntwo\tthree\x1b[31mred"))],
        );
        assert!(
            render(&snap, false).contains("ODD=one\\ntwo\\tthree\\u{1b}[31mred\n"),
            "{}",
            render(&snap, false)
        );
    }

    #[test]
    fn non_utf8_shows_replacement_characters() {
        let snap = snapshot(Source::Terminal, vec![var("X", Some(b"caf\xe9"))]);
        assert!(render(&snap, false).contains("X=caf\u{fffd}\n"));
    }

    #[test]
    fn the_capture_time_is_shown_in_the_given_zone() {
        use std::time::Duration;
        // 2026-12-11 12:00:00 UTC.
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_796_990_400);
        assert_eq!(local_time(time, &TimeZone::UTC), "2026-12-11 12:00:00 UTC");
        let plus_two = TimeZone::fixed(jiff::tz::offset(2));
        assert_eq!(local_time(time, &plus_two), "2026-12-11 14:00:00 +02");
    }

    #[test]
    fn headings_for_each_context() {
        let other = Context {
            host: Host::Ssh {
                alias_or_host: "build-box".into(),
            },
            user: UserMode::Other("postgres".into()),
            source: Source::Project(RawText::from("/srv/app")),
        };
        assert_eq!(
            heading(&other),
            "Project /srv/app · user postgres · build-box"
        );
        let own = Context {
            host: Host::Local,
            user: UserMode::Administrator,
            source: Source::Process(std::process::id()),
        };
        assert!(heading(&own).ends_with("(this program) · administrator · this machine"));
    }
}
