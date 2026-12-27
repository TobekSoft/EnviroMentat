//! The flat view as text (`show --terminal`): one line per variable, then the problems,
//! the notes and the status line. The view holds the facts and their words; this only
//! lays them out for a terminal (spec §4).

use std::io::{self, Write};

use enviromentat_core::masking::MASK;
use enviromentat_view::flat::{Change, FlatView, Row};
use enviromentat_view::{Part, Value};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::text::escape;

/// Writes `view`, with its capture time in `zone`.
pub fn write(out: &mut impl Write, view: &FlatView, zone: &TimeZone) -> io::Result<()> {
    writeln!(out, "{}", view.context.words)?;
    for not_shown in &view.not_shown {
        writeln!(out, "{}", not_shown.words)?;
    }
    writeln!(out)?;

    let refreshed = view.rows.iter().any(|row| row.change.is_some());
    let shown: Vec<&Row> = view.rows.iter().filter(|row| row.matches).collect();
    if let Some(filter) = &view.filter {
        writeln!(
            out,
            "Matching \"{}\": {} of {} settings.",
            escape(filter),
            shown.len(),
            view.rows.len()
        )?;
    }
    if view.rows.is_empty() {
        writeln!(out, "No startup file read here sets anything.")?;
    }
    let mut any_masked = false;
    for row in shown {
        let name = escape(&row.name.to_string_lossy());
        let (sign, value) = match &row.setting.value {
            Value::Unset => (" ", "(unset)".to_string()),
            Value::Masked => {
                any_masked = true;
                ("=", MASK.to_string())
            }
            Value::Set { parts, .. } => ("=", in_words(parts)),
        };
        // In brackets: where it's set, how many more lines set it, and what it hangs on.
        // Every reason a line may be wrong is in `files` (spec §10, Values in words).
        let mut set_by = escape(&row.set_by.words);
        if let Some(more) = &row.more_lines {
            set_by = format!("{set_by} {more}");
        }
        let mut why = vec![set_by];
        why.extend(row.only_if.clone());
        // With a refresh, a mark in front: + new, ~ changed, ? not compared.
        let mark = match row.change.as_ref().map(|change| change.fact) {
            Some(Change::New) => "+ ",
            Some(Change::Changed) => "~ ",
            Some(Change::NotCompared) => "? ",
            Some(Change::Same) | None if refreshed => "  ",
            _ => "",
        };
        writeln!(out, "{mark}{name}{sign}{value}  ({})", why.join("; "))?;
    }
    if !view.gone.is_empty() {
        let names: Vec<String> = view
            .gone
            .iter()
            .map(|gone| escape(&gone.fact.to_string_lossy()))
            .collect();
        writeln!(out, "- Gone since the last capture: {}", names.join(", "))?;
    }
    if refreshed {
        writeln!(
            out,
            "(+ new, ~ changed, ? not compared: a hidden value's changes can't be seen)"
        )?;
    }

    if !view.problems.is_empty() || !view.fixed.is_empty() {
        writeln!(out)?;
    }
    for problem in &view.problems {
        let places: Vec<&str> = problem.at.iter().map(|at| at.words.as_str()).collect();
        let since = match &problem.since {
            Some(since) => format!(" ({})", since.words),
            None => String::new(),
        };
        writeln!(
            out,
            "{}{since}: {} ({})",
            problem.grade.words,
            escape(&problem.words),
            escape(&places.join(", "))
        )?;
    }
    for problem in &view.fixed {
        writeln!(
            out,
            "Fixed since the last capture: {}",
            escape(&problem.words)
        )?;
    }

    // What wasn't checked, so the count above doesn't claim more (spec §10): each file
    // once, with every way the shell reaches it.
    if !view.files_not_checked.is_empty() {
        writeln!(out)?;
        writeln!(out, "Not checked ({}):", view.files_not_checked.len())?;
    }
    for entry in &view.files_not_checked {
        writeln!(out, "  {}", escape(&entry.file.words))?;
        for way in &entry.reached {
            writeln!(out, "    {}", escape(way))?;
        }
    }

    if let Some(who) = &view.who_sees_changes {
        writeln!(out)?;
        writeln!(out, "{}", who.words)?;
    }

    if !view.notes.is_empty() {
        writeln!(out)?;
    }
    for note in &view.notes {
        writeln!(out, "Note: {}", escape(&note.words))?;
    }

    writeln!(out)?;
    writeln!(out, "{}", status_line(view, zone))?;
    if any_masked {
        writeln!(
            out,
            "Values of settings that may be secret are masked ({MASK}). Use --reveal to show them."
        )?;
    }
    Ok(())
}

/// A value with each part that isn't known in its place, in words, set apart by `‹…›`:
/// "/home/sam/bin:‹from the login›".
fn in_words(parts: &[Part]) -> String {
    parts
        .iter()
        .map(|part| match part {
            Part::Known(text) => escape(&text.to_string_lossy()),
            Part::Unknown(unknown) => format!("‹{}›", escape(&unknown.words)),
        })
        .collect()
}

/// The status line (spec §10): distro · (not checked for the release, if so) · init ·
/// shell · session type · host · who · captured at · problems. The problems' count gets a
/// ⚠ when there are any, so it isn't told by wording alone.
fn status_line(view: &FlatView, zone: &TimeZone) -> String {
    let status = &view.status;
    let problems = if status.likely_mistakes + status.worth_a_look > 0 {
        format!("⚠ {}", status.problems)
    } else {
        status.problems.clone()
    };
    let distro = escape(&status.distro);
    let distro = match &status.not_checked {
        Some(not_checked) => vec![distro, not_checked.clone()],
        None => vec![distro],
    };
    distro
        .into_iter()
        .chain([
            escape(&status.init),
            escape(&status.shell),
            escape(&status.session_type),
            escape(&status.host),
            format!("as {}", escape(&status.user)),
            format!("captured {}", local_time(view.captured_at, zone)),
            problems,
        ])
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Seconds since 1970 as the date and time in `zone`, e.g. "2026-12-11 19:42".
fn local_time(seconds: u64, zone: &TimeZone) -> String {
    let timestamp = i64::try_from(seconds)
        .ok()
        .and_then(|seconds| Timestamp::from_second(seconds).ok());
    match timestamp {
        Some(timestamp) => timestamp
            .to_zoned_datetime(zone.clone())
            .strftime("%Y-%m-%d %H:%M")
            .to_string(),
        None => "at an unknown time".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enviromentat_core::RawText;
    use enviromentat_core::model::{
        Checked, Context, Host, Layer, Location, NotChecked, Origin, Provenance, Rules, Source,
        SystemInfo, UserMode, Var, WhyNotChecked,
    };
    use enviromentat_view::Reveal;
    use enviromentat_view::flat::{Request, WhatWasRead, build, refresh};

    fn var(name: &str, value: &str, line: u32) -> Var {
        let layer = |line: u32| Layer {
            origin: Origin::Profile,
            location: Some(Location {
                file: RawText::from("/home/u/.profile"),
                line: Some(line),
            }),
            via: Vec::new(),
            value: Some(RawText::from(value)),
            provenance: Provenance::Parsed,
            doubts: vec![],
            skipped: None,
            effect: enviromentat_core::model::Effect::Replaces,
        };
        Var::new(RawText::from(name), vec![layer(line)])
    }

    fn view(vars: &[Var], filter: Option<&str>) -> FlatView {
        view_with(vars, filter, &[])
    }

    fn view_with(vars: &[Var], filter: Option<&str>, not_checked: &[NotChecked]) -> FlatView {
        let request = Request {
            context: Context {
                host: Host::Local,
                user: UserMode::Current,
                source: Source::Terminal,
            },
            reveal: Reveal::None,
            filter: filter.map(str::to_string),
        };
        let system = SystemInfo {
            distro: Some("Example Linux 1.0".to_string()),
            init: Some("systemd".to_string()),
            shell: Some("/bin/bash".to_string()),
            session_type: None,
            display_manager: None,
            // A release the rules weren't checked for, so the status line says so.
            rules: Some(Rules {
                platform: "Ubuntu".to_string(),
                release: Some("26.04".to_string()),
                checked: Checked::NotChecked,
            }),
        };
        // 2026-12-11 12:00:00 UTC.
        build(
            &request,
            WhatWasRead {
                vars,
                notes: &[],
                not_checked,
            },
            system,
            1_796_990_400,
            std::path::Path::new("/home/u"),
            // No list entry's path is there: these tests are about the table.
            &|_| enviromentat_core::lists::OnDisk::Missing,
        )
    }

    fn render(view: &FlatView) -> String {
        let mut out = Vec::new();
        write(&mut out, view, &TimeZone::UTC).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn rows_problems_and_the_status_line() {
        let vars = [
            var("EDITOR", "vim", 2),
            var("Path", "/opt/bin", 3),
            var("GH_TOKEN", "fixture-secret", 4),
        ];
        assert_eq!(
            render(&view(&vars, None)),
            "\
Your settings, and where each comes from
Read as a login shell reads the files. A terminal window gets most of this from your desktop login, then reads ~/.bashrc again, so a name set in both places can end differently there. What the desktop adds isn't shown yet.

EDITOR=vim  (~/.profile:2)
GH_TOKEN=••••••••  (~/.profile:4)
Path=/opt/bin  (~/.profile:3)

Likely a mistake: `Path` differs from `PATH` only in upper and lower case, so it's a different setting: programs that read `PATH` don't see it. (~/.profile:3)

Example Linux 1.0 · not checked for 26.04 · systemd · /bin/bash · not detected · this computer · as you · captured 2026-12-11 12:00 · ⚠ 1 likely mistake
Values of settings that may be secret are masked (••••••••). Use --reveal to show them.
"
        );
    }

    #[test]
    fn files_not_checked_are_counted_and_listed() {
        let at = |file: &str, line| Location {
            file: RawText::from(file),
            line: Some(line),
        };
        let user_completion = NotChecked {
            path: RawText::from("$user_completion"),
            why: WhyNotChecked::PathNotKnown,
            reached: vec![
                vec![at("/etc/profile.d/c.sh", 12), at("/usr/share/c", 2281)],
                vec![at("/home/u/.bashrc", 113), at("/usr/share/c", 2281)],
            ],
        };
        let text = render(&view_with(
            &[var("EDITOR", "vim", 2)],
            None,
            &[user_completion],
        ));
        assert!(
            text.contains(
                "\n\nNot checked (1):\n  $user_completion: its path is known only when bash runs\n\
                 \x20   /etc/profile.d/c.sh:12 → /usr/share/c:2281\n\
                 \x20   ~/.bashrc:113 → /usr/share/c:2281\n"
            ),
            "{text}"
        );
        assert!(
            text.contains("captured 2026-12-11 12:00 · No problems found · 1 file not checked\n"),
            "{text}"
        );
    }

    #[test]
    fn a_value_says_what_isnt_known_and_what_it_hangs_on() {
        use enviromentat_core::model::{Condition, Doubt, Unknown};
        let mut path = var("PATH", "/home/u/bin:$PATH", 9);
        path.layers[0].doubts = vec![
            Doubt::MayNotRun(Condition::If),
            Doubt::PartlyKnown(vec![Unknown::FromLogin(RawText::from("PATH"))]),
        ];
        path.layers
            .insert(0, var("PATH", "/usr/bin", 2).layers[0].clone());
        let text = render(&view(&[path], None));
        assert!(
            text.contains(
                "PATH=/home/u/bin:‹from the login›  (~/.profile:9 and 1 more line; only if line 9 runs)\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn search_shows_only_matching_rows() {
        let vars = [var("EDITOR", "vim", 1), var("PAGER", "less", 2)];
        let text = render(&view(&vars, Some("vim")));
        assert!(
            text.contains("Matching \"vim\": 1 of 2 settings.\n"),
            "{text}"
        );
        assert!(text.contains("EDITOR=vim"), "{text}");
        assert!(!text.contains("PAGER"), "{text}");
    }

    #[test]
    fn refresh_marks_rows() {
        let before = view(
            &[var("A", "1", 1), var("B", "1", 2), var("C", "1", 3)],
            None,
        );
        let now = view(
            &[var("A", "1", 1), var("B", "2", 2), var("D", "1", 4)],
            None,
        );
        let text = render(&refresh(&before, now).unwrap());
        assert!(text.contains("\n  A=1  ("), "{text}");
        assert!(text.contains("\n~ B=2  ("), "{text}");
        assert!(text.contains("\n+ D=1  ("), "{text}");
        assert!(
            text.contains("- Gone since the last capture: C\n"),
            "{text}"
        );
    }
}
