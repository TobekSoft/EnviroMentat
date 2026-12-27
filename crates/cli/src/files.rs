//! The text form of the startup files: each group in its reader's order, each file with
//! what it sets, line by line (spec §14, M3).

use std::io::{self, Write};

use enviromentat_core::masking::MASK;
use enviromentat_core::model::{FileNote, LineNote, Sourced};
use enviromentat_view::Value;
use enviromentat_view::files::{FileEntry, FilesView, Line};

use crate::text::escape;

/// Writes the view as text: each group in its reader's order, each file with what it
/// sets, line by line. The view holds the facts and their words; this only lays them out
/// for a terminal (spec §4).
pub fn write(out: &mut impl Write, view: &FilesView) -> io::Result<()> {
    let mut any_masked = false;
    for (index, group) in view.groups.iter().enumerate() {
        if index > 0 {
            writeln!(out)?;
        }
        writeln!(out, "{}", group.reader.words)?;
        if group.files.is_empty() {
            writeln!(out, "  (no files found)")?;
        }
        for file in &group.files {
            let path = escape(&file.shown_path);
            let owner = &file.owner.words;
            match &file.skipped {
                Some(why) => writeln!(out, "  {path}  [{owner}] ({})", escape(&why.words))?,
                None => writeln!(out, "  {path}  [{owner}]")?,
            }
            write_file(out, file, "    ", &mut any_masked)?;
        }
        for note in &group.notes {
            writeln!(out, "  Note: {}", escape(&note.words))?;
        }
        for problem in &group.problems {
            let places: Vec<&str> = problem.at.iter().map(|at| at.words.as_str()).collect();
            writeln!(
                out,
                "  {}: {} ({})",
                problem.grade.words,
                escape(&problem.words),
                escape(&places.join(", "))
            )?;
        }
    }
    if any_masked {
        writeln!(out)?;
        writeln!(
            out,
            "Values of settings that may be secret are masked ({MASK}). Use --reveal to show them."
        )?;
    }
    Ok(())
}

/// A file's lines, with the files it reads in line order, each indented under its
/// reading line; then its notes. `indent` is the file's own lines' indent.
fn write_file(
    out: &mut impl Write,
    file: &FileEntry,
    indent: &str,
    any_masked: &mut bool,
) -> io::Result<()> {
    let mut sourced = file.sourced.iter().peekable();
    for line in &file.lines {
        let number = line.line.unwrap_or(0);
        // The files read before this line come first.
        while let Some(read) = sourced.next_if(|read| read.line < number) {
            write_sourced(out, read.line, &read.file, indent, any_masked)?;
        }
        write_line(out, line, indent, any_masked)?;
    }
    for read in sourced {
        write_sourced(out, read.line, &read.file, indent, any_masked)?;
    }
    for note in &file.notes {
        // A followed file already shows, indented under its reading line.
        let followed = matches!(
            note.fact,
            FileNote::Line {
                note: LineNote::ReadsAnotherFile {
                    outcome: Sourced::Followed,
                    ..
                },
                ..
            }
        );
        if !followed {
            writeln!(out, "{indent}Note: {}", escape(&note.words))?;
        }
    }
    Ok(())
}

fn write_sourced(
    out: &mut impl Write,
    line: u32,
    file: &FileEntry,
    indent: &str,
    any_masked: &mut bool,
) -> io::Result<()> {
    let path = escape(&file.shown_path);
    writeln!(
        out,
        "{indent}line {line}: reads {path}  [{}]",
        file.owner.words
    )?;
    write_file(out, file, &format!("{indent}  "), any_masked)
}

fn write_line(
    out: &mut impl Write,
    line: &Line,
    indent: &str,
    any_masked: &mut bool,
) -> io::Result<()> {
    let name = escape(&line.name.to_string_lossy());
    let (sign, value) = match &line.setting.value {
        Value::Unset => (" ", "(unset)".to_string()),
        Value::Masked => {
            *any_masked = true;
            ("=", MASK.to_string())
        }
        Value::Set { shown, .. } => ("=", escape(shown)),
    };
    // A line that doesn't run says why, rather than how sure its value is.
    let doubts = match (&line.skipped, &line.setting.doubts_words) {
        (Some(why), _) => format!("  ({})", escape(&why.words)),
        (None, Some(why)) => format!("  ({})", escape(why)),
        (None, None) => String::new(),
    };
    let number = line.line.unwrap_or(0);
    writeln!(out, "{indent}line {number}: {name}{sign}{value}{doubts}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use enviromentat_collect_local::startup::Group;
    use enviromentat_core::RawText;
    use enviromentat_core::model::{Origin, Owner, Reader, SkipReason};
    use enviromentat_core::startup::shell;
    use enviromentat_core::startup::stack::{Source, StartupFile};
    use enviromentat_view::Reveal;

    /// The collector's rule in short: the home folder, or not.
    fn owner(path: &RawText) -> Owner {
        if path.as_bytes().starts_with(b"/home/u/") {
            Owner::Yours
        } else {
            Owner::System
        }
    }

    fn file(path: &str, text: &str, skipped: Option<SkipReason>) -> StartupFile {
        StartupFile {
            origin: Origin::Profile,
            path: RawText::from(path),
            skipped,
            parsed: shell::parse(text.as_bytes()),
            by_language: false,
            sources: Vec::new(),
        }
    }

    fn render(groups: &[(Reader, Group)], revealed: bool) -> String {
        let start = [(RawText::from("HOME"), Some(RawText::from("/home/u")))];
        let reveal = if revealed { Reveal::All } else { Reveal::None };
        let view = enviromentat_view::files::build(
            groups,
            &start,
            &reveal,
            std::path::Path::new("/home/u"),
            None,
            &owner,
        );
        let mut out = Vec::new();
        write(&mut out, &view).unwrap();
        String::from_utf8(out).unwrap()
    }

    fn login_group() -> Group {
        Group {
            files: vec![
                file(
                    "/etc/profile",
                    "export PATH=/usr/bin\nif true; then export EXTRA=1; fi\n",
                    None,
                ),
                file(
                    "/home/u/.bash_profile",
                    "export PATH=\"$HOME/bin:$PATH\" API_TOKEN=fixture-secret\nunset EXTRA\n",
                    None,
                ),
                file(
                    "/home/u/.profile",
                    ". ~/.bashrc\nexport EDITOR=nano\n",
                    Some(SkipReason::NotFirstExisting {
                        read_instead: RawText::from("~/.bash_profile"),
                        among: vec![
                            RawText::from("~/.bash_profile"),
                            RawText::from("~/.profile"),
                        ],
                    }),
                ),
            ],
            notes: vec![],
        }
    }

    #[test]
    fn files_lines_and_labels() {
        assert_eq!(
            render(&[(Reader::LoginShell, login_group())], false),
            "\
Login shell (bash -l), in the order it reads them
  /etc/profile  [System]
    line 1: PATH=/usr/bin
    line 2: EXTRA=1  (may not run: inside an `if`)
  ~/.bash_profile  [Yours]
    line 1: PATH=/home/u/bin:/usr/bin
    line 1: API_TOKEN=••••••••
    line 2: EXTRA (unset)
  ~/.profile  [Yours] (not read here: ~/.bash_profile exists, and bash reads only the first of ~/.bash_profile and ~/.profile)
    line 2: EDITOR=nano
  Worth a look: `~/.profile` sets `EDITOR`, but bash doesn't read it here: it reads only the first of its startup files that exists, and that's `~/.bash_profile`. A line `. ~/.profile` in `~/.bash_profile` reads it too. (~/.profile:2)

Values of settings that may be secret are masked (••••••••). Use --reveal to show them.
"
        );
    }

    #[test]
    fn followed_files_sit_under_their_reading_line() {
        let mut bashrc = file("/home/u/.bashrc", "export A=1\n. /etc/gone\n", None);
        bashrc.sources.push(Source {
            line: 2,
            written: b"/etc/gone".to_vec(),
            path: RawText::from("/etc/gone"),
            outcome: Sourced::NotThere,
            file: None,
        });
        let mut profile = file(
            "/home/u/.profile",
            "export EDITOR=vi\n. ~/.bashrc\nexport B=\"$A\"\n",
            None,
        );
        profile.sources.push(Source {
            line: 2,
            written: b"~/.bashrc".to_vec(),
            path: RawText::from("/home/u/.bashrc"),
            outcome: Sourced::Followed,
            file: Some(bashrc),
        });
        let group = Group {
            files: vec![profile],
            notes: vec![],
        };
        assert_eq!(
            render(&[(Reader::LoginShell, group)], false),
            "\
Login shell (bash -l), in the order it reads them
  ~/.profile  [Yours]
    line 1: EDITOR=vi
    line 2: reads ~/.bashrc  [Yours]
      line 1: A=1
      Note: Line 2: reads /etc/gone, which doesn't exist, so it sets nothing.
    line 3: B=1
"
        );
    }

    #[test]
    fn reveal_shows_secrets_and_drops_the_hint() {
        let text = render(&[(Reader::LoginShell, login_group())], true);
        assert!(text.contains("API_TOKEN=fixture-secret\n"), "{text}");
        assert!(!text.contains("--reveal"), "{text}");
    }

    #[test]
    fn empty_groups_and_group_notes() {
        let group = Group {
            files: vec![],
            notes: vec![enviromentat_core::model::Note::StartedWith],
        };
        assert_eq!(
            render(
                &[
                    (Reader::Pam, Group::default()),
                    (Reader::EnvironmentD, group)
                ],
                false
            ),
            "Login (PAM), every file it may read; which ones it does depends on the login\n  \
             (no files found)\n\nsystemd user session (environment.d), in the order it reads \
             them\n  (no files found)\n  Note: Shows the settings \
             this program started with; changes it made to itself later don't show.\n"
        );
    }

    #[test]
    fn control_characters_in_values_are_escaped() {
        // A real escape byte (0x1b) inside a double-quoted value.
        let group = Group {
            files: vec![file("/etc/profile", "export A=\"\u{1b}[31mred\"\n", None)],
            notes: vec![],
        };
        let text = render(&[(Reader::LoginShell, group)], false);
        assert!(text.contains("A=\\u{1b}[31mred"), "{text}");
    }
}
