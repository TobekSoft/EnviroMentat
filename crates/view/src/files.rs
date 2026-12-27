//! The startup-files view: each group of files in its reader's order, each file with what
//! it sets, line by line (spec §14, M3; the CLI's `files`). A file another one reads with
//! `. file` sits inside that one, at the reading line (spec §7.2).

use std::path::Path;

use serde::{Deserialize, Serialize};

use enviromentat_collect_local::startup::{self, Group, Places};
use enviromentat_core::RawText;
use enviromentat_core::model::{
    FileNote, Host, Layer, LineNote, Location, Note, Owner, Reader, SkipReason, Sourced, UserMode,
    Var,
};
use enviromentat_core::server::ServerName;
use enviromentat_core::startup::stack::{self, Elsewhere, Folders, Shell, StartupFile};
use enviromentat_words as words;

use crate::flat::matches;
use crate::{FORMAT, ProblemEntry, Reveal, Setting, Worded, problems_of, tilde};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesView {
    pub format: u32,
    /// Which view this is, for a reader of the JSON: always "startup-files".
    pub view: String,
    pub host: Host,
    pub user: UserMode,
    /// The search the view was asked for, if any.
    pub filter: Option<String>,
    pub groups: Vec<FileGroup>,
}

impl FilesView {
    /// The view with a search on: each line is marked by whether its name or shown value
    /// matches `filter`, by the flat view's rule (spec §10). Every line stays in the view.
    pub fn search(mut self, filter: Option<String>) -> Self {
        for group in &mut self.groups {
            for file in &mut group.files {
                mark(file, filter.as_deref());
            }
        }
        self.filter = filter;
        self
    }

    /// The view as one of `server`, which made it and calls itself this computer (spec §7.4).
    pub fn on_server(mut self, server: &ServerName) -> Self {
        self.host = crate::ssh_host(server);
        self
    }
}

/// Marks the lines of `file`, and of every file it reads, that match `filter`.
fn mark(file: &mut FileEntry, filter: Option<&str>) {
    for line in &mut file.lines {
        line.matches = matches(&line.name, &line.setting.value, filter);
    }
    for sourced in &mut file.sourced {
        mark(&mut sourced.file, filter);
    }
}

/// The files one program reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileGroup {
    pub reader: Worded<Reader>,
    /// Whether the flat view draws on these files. The others wait for M6 (spec §10).
    pub in_flat_view: bool,
    pub files: Vec<FileEntry>,
    /// The runs of files that set nothing, for a front end to fold: "4 files that set
    /// nothing".
    pub set_nothing: Vec<Worded<FileRun>>,
    /// About the group as a whole (a folder that couldn't be read, a generator).
    pub notes: Vec<Worded<Note>>,
    /// Problems with the names the files set, as this reader gets them: likely mistakes
    /// first.
    pub problems: Vec<ProblemEntry>,
}

/// Files next to each other in a group: `count` of them, from place `first` in its `files`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRun {
    pub first: usize,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: RawText,
    /// The path as people read it: "~/.profile" (spec §10).
    pub shown_path: String,
    /// Whose it is, by where it is: yours, the system's or an app's (spec §10).
    pub owner: Worded<Owner>,
    /// Why this reader passes over the file, if it does; what it sets is still listed.
    pub skipped: Option<Worded<SkipReason>>,
    /// What it sets, in line order.
    pub lines: Vec<Line>,
    pub notes: Vec<Worded<FileNote>>,
    /// The files it reads with `. file` that were followed, each at its reading line.
    pub sourced: Vec<SourcedEntry>,
}

/// A file read by another with `. file` (spec §7.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcedEntry {
    /// The reading line, in the file that holds this entry.
    pub line: u32,
    pub file: FileEntry,
}

/// One setting on one line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// Counted from 1; `None` if not known.
    pub line: Option<u32>,
    pub name: RawText,
    pub setting: Setting,
    /// Why the line may not set anything: "may not run: inside an `if`". Not why its value
    /// may be wrong, which `setting` says too.
    pub only_if: Option<String>,
    /// Why this line doesn't run when its file is read (a folder check, spec §7.2). Left
    /// out when it runs, and when the whole file is skipped: the file says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<Worded<SkipReason>>,
    /// Whether the line matches the search (always, without one).
    pub matches: bool,
}

/// Reads the startup files on this machine (under `places`) and builds the view.
pub fn startup_files(places: &Places, reveal: &Reveal) -> FilesView {
    let start = startup::inherited(places);
    let groups = [
        (Reader::LoginShell, startup::login_shell(places)),
        (Reader::Pam, startup::pam(places)),
        (Reader::EnvironmentD, startup::environment_d(places)),
    ];
    let folders = |path: &RawText| places.on_disk(path);
    let owner = |path: &RawText| places.owner(path);
    build(
        &groups,
        &start,
        reveal,
        &places.home,
        Some(&folders),
        &owner,
    )
}

/// The view of `groups`. `start` is what is known before the first file (for `$`
/// references); `home` is the account's home folder (list duplicates from the system's
/// own files aren't counted); `folders` decides the folder checks (spec §7.2), which stay
/// doubts with `None`; `owner` says whose the file at a path is, as the collector finds it.
pub fn build(
    groups: &[(Reader, Group)],
    start: &[(RawText, Option<RawText>)],
    reveal: &Reveal,
    home: &Path,
    folders: Option<Folders>,
    owner: &dyn Fn(&RawText) -> Owner,
) -> FilesView {
    // The login shell is a terminal's (`bash -il`): interactive. The other readers'
    // files have no interactive checks, so the choice changes nothing for them.
    let alone: Vec<Elsewhere> = groups
        .iter()
        .map(|(_, group)| {
            let none = Elsewhere::new();
            let vars =
                stack::assemble_beside(&group.files, start, &none, Shell::Interactive, folders);
            stack::set_in_environment(&vars)
        })
        .collect();
    let groups = groups
        .iter()
        .enumerate()
        .map(|(index, (reader, group))| {
            // What the other groups set in the environment: a plain assignment here to
            // one of those names may reach it (spec §7.2).
            let mut elsewhere = Elsewhere::new();
            for (_, set) in alone
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
            {
                for (name, places) in set {
                    elsewhere
                        .entry(name.clone())
                        .or_default()
                        .extend(places.iter().cloned());
                }
            }
            let vars = stack::assemble_beside(
                &group.files,
                start,
                &elsewhere,
                Shell::Interactive,
                folders,
            );
            let files: Vec<FileEntry> = group
                .files
                .iter()
                .map(|file| entry(file, &[], &vars, reveal, home, owner))
                .collect();
            FileGroup {
                reader: Worded {
                    fact: *reader,
                    words: words::reader(*reader),
                },
                in_flat_view: *reader == Reader::LoginShell,
                set_nothing: runs_that_set_nothing(&files),
                files,
                notes: group
                    .notes
                    .iter()
                    .map(|note| Worded {
                        fact: note.clone(),
                        words: tilde(words::note(note), home),
                    })
                    .collect(),
                problems: problems_of(&vars, home),
            }
        })
        .collect();
    FilesView {
        format: FORMAT,
        view: "startup-files".to_string(),
        host: Host::Local,
        user: UserMode::Current,
        filter: None,
        groups,
    }
}

/// The runs of files that set nothing. A file passed over isn't in one: it says why in its
/// place (spec §10).
fn runs_that_set_nothing(files: &[FileEntry]) -> Vec<Worded<FileRun>> {
    let mut runs: Vec<FileRun> = Vec::new();
    for (index, file) in files.iter().enumerate() {
        if file.skipped.is_some() || !sets_nothing(file) {
            continue;
        }
        match runs.last_mut() {
            Some(run) if run.first + run.count == index => run.count += 1,
            _ => runs.push(FileRun {
                first: index,
                count: 1,
            }),
        }
    }
    runs.into_iter()
        .map(|run| Worded {
            words: words::files_that_set_nothing(run.count),
            fact: run,
        })
        .collect()
}

/// Whether `file` surely sets nothing: no line in it or in a file it reads does, and nothing
/// about it is left unsaid. One that reads a file the app didn't may set something there, and
/// a line that was ignored was meant to, so those stay in view with their notes.
fn sets_nothing(file: &FileEntry) -> bool {
    let harmless = |note: &Worded<FileNote>| {
        matches!(
            note.fact,
            FileNote::Line {
                note: LineNote::ReadsAnotherFile {
                    outcome: Sourced::Followed | Sourced::NotThere | Sourced::SetsNothing,
                    ..
                },
                ..
            }
        )
    };
    file.lines.is_empty()
        && file.notes.iter().all(harmless)
        && file.sourced.iter().all(|read| sets_nothing(&read.file))
}

/// One file's entry, the files it read inside it. `via` is how it was reached: the
/// reading lines, outermost first (empty for a file read directly).
fn entry(
    file: &StartupFile,
    via: &[Location],
    vars: &[Var],
    reveal: &Reveal,
    home: &Path,
    owner: &dyn Fn(&RawText) -> Owner,
) -> FileEntry {
    let whose = owner(&file.path);
    let sourced = file
        .sources
        .iter()
        .filter_map(|source| {
            let read = source.file.as_ref()?;
            // `to_vec` copies the slice into a Vec this entry can add its own line to.
            let mut inner = via.to_vec();
            inner.push(Location {
                file: file.path.clone(),
                line: Some(source.line),
            });
            Some(SourcedEntry {
                line: source.line,
                file: entry(read, &inner, vars, reveal, home, owner),
            })
        })
        .collect();
    FileEntry {
        path: file.path.clone(),
        shown_path: tilde(file.path.to_string_lossy().into_owned(), home),
        owner: Worded {
            fact: whose,
            words: words::owner(whose),
        },
        skipped: file.skipped.as_ref().map(|why| Worded {
            fact: why.clone(),
            words: tilde(words::skip_reason(why), home),
        }),
        lines: lines_of(vars, file, via, reveal, home),
        notes: file
            .notes()
            .into_iter()
            .map(|note| Worded {
                words: tilde(words::file_note(&note), home),
                fact: note,
            })
            .collect(),
        sourced,
    }
}

/// The settings from `file` reached through `via`, in line order. A file read twice
/// (`~/.cargo/env` from both `~/.bashrc` and `~/.profile`) has its layers told apart by
/// `via`.
fn lines_of(
    vars: &[Var],
    file: &StartupFile,
    via: &[Location],
    reveal: &Reveal,
    home: &Path,
) -> Vec<Line> {
    let path = &file.path;
    let mut found: Vec<(&Var, &Layer)> = vars
        .iter()
        .flat_map(|var| var.layers.iter().map(move |layer| (var, layer)))
        .filter(|(_, layer)| {
            layer.via == via
                && layer
                    .location
                    .as_ref()
                    .is_some_and(|location| &location.file == path)
        })
        .collect();
    // A stable sort keeps several settings on one line in the order written.
    found.sort_by_key(|(_, layer)| layer.location.as_ref().and_then(|l| l.line));
    found
        .into_iter()
        .map(|(var, layer)| Line {
            line: layer.location.as_ref().and_then(|l| l.line),
            name: var.name.clone(),
            setting: Setting::of(var, layer, path, reveal, home),
            only_if: words::why_only_if(&layer.doubts, path).map(|why| tilde(why, home)),
            matches: true,
            skipped: layer
                .skipped
                .as_ref()
                .filter(|_| file.skipped.is_none())
                .map(|why| Worded {
                    fact: why.clone(),
                    words: tilde(words::skip_reason(why), home),
                }),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Value;
    use enviromentat_core::model::{Condition, Doubt, Origin};
    use enviromentat_core::startup::shell;
    use enviromentat_core::startup::stack::{Source, StartupFile};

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

    fn view(reveal: &Reveal) -> FilesView {
        let mut bash_profile = file(
            "/home/u/.bash_profile",
            "export API_TOKEN=fixture-secret\nunset EXTRA\n. ~/.bashrc\n",
            None,
        );
        // What the collector makes of line 3 when there is no ~/.bashrc.
        bash_profile.sources.push(Source {
            line: 3,
            written: b"~/.bashrc".to_vec(),
            path: RawText::from("/home/u/.bashrc"),
            outcome: Sourced::NotThere,
            file: None,
        });
        let group = Group {
            files: vec![
                file(
                    "/etc/profile",
                    "export PATH=/usr/bin\nif true; then export EXTRA=1; fi\n",
                    None,
                ),
                bash_profile,
                file(
                    "/home/u/.profile",
                    "export EDITOR=nano\n",
                    Some(SkipReason::TurnedOff),
                ),
            ],
            notes: vec![Note::RunsPrograms {
                program: RawText::from("/gen"),
            }],
        };
        let start = [(RawText::from("HOME"), Some(RawText::from("/home/u")))];
        build(
            &[(Reader::LoginShell, group)],
            &start,
            reveal,
            Path::new("/home/u"),
            None,
            &owner,
        )
    }

    fn line(view: &FilesView, file: usize, index: usize) -> &Line {
        &view.groups[0].files[file].lines[index]
    }

    #[test]
    fn files_lines_and_their_words() {
        let view = view(&Reveal::None);
        let group = &view.groups[0];
        assert_eq!(group.reader.fact, Reader::LoginShell);
        assert_eq!(group.files.len(), 3);
        assert_eq!(group.notes[0].words, words::note(&group.notes[0].fact));

        let extra = line(&view, 0, 1);
        assert_eq!(extra.line, Some(2));
        assert_eq!(
            extra.setting.doubts[0].fact,
            Doubt::MayNotRun(Condition::If)
        );
        assert_eq!(
            extra.setting.doubts_words.as_deref(),
            Some("may not run: inside an `if`")
        );
        assert_eq!(line(&view, 1, 1).setting.value, Value::Unset);

        let skipped = &group.files[2];
        assert_eq!(
            skipped.skipped.as_ref().unwrap().fact,
            SkipReason::TurnedOff
        );
        assert_eq!(skipped.lines[0].name, RawText::from("EDITOR"));
        assert_eq!(group.files[1].notes.len(), 1);
        assert_eq!(group.files[0].owner.words, "System");
        assert_eq!(group.files[1].owner.words, "Yours");
    }

    #[test]
    fn secrets_stay_out_unless_revealed() {
        let masked = view(&Reveal::None);
        let token = line(&masked, 1, 0);
        assert!(token.setting.sensitive);
        assert_eq!(token.setting.value, Value::Masked);
        let json = serde_json::to_string(&masked).unwrap();
        assert!(!json.contains("fixture-secret"), "{json}");

        for reveal in [Reveal::All, Reveal::Names(vec![RawText::from("API_TOKEN")])] {
            let shown = view(&reveal);
            assert!(matches!(
                &line(&shown, 1, 0).setting.value,
                Value::Set { value, .. } if *value == RawText::from("fixture-secret")
            ));
        }
        let other = view(&Reveal::Names(vec![RawText::from("OTHER")]));
        assert_eq!(line(&other, 1, 0).setting.value, Value::Masked);
    }

    #[test]
    fn a_plain_assignment_shows_when_another_group_sets_the_name() {
        use enviromentat_core::startup::environment_d;
        let profile = Group {
            files: vec![file(
                "/home/u/.profile",
                "JAVA_HOME=/opt/java\nHISTSIZE=1000\n",
                None,
            )],
            notes: Vec::new(),
        };
        let env_d = Group {
            files: vec![StartupFile::new(
                Origin::EnvironmentD,
                RawText::from("/etc/environment.d/50-java.conf"),
                environment_d::parse(b"JAVA_HOME=/usr/lib/jvm/default\n"),
            )],
            notes: Vec::new(),
        };
        let view = build(
            &[(Reader::LoginShell, profile), (Reader::EnvironmentD, env_d)],
            &[],
            &Reveal::None,
            Path::new("/home/u"),
            None,
            &owner,
        );
        let lines = &view.groups[0].files[0].lines;
        // HISTSIZE: a shell variable, no layer.
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].name, RawText::from("JAVA_HOME"));
        assert_eq!(
            lines[0].setting.doubts_words.as_deref(),
            Some(
                "may not reach the environment: only if already exported, as \
                 /etc/environment.d/50-java.conf line 1 does"
            )
        );
        // The environment.d line itself is sure.
        assert_eq!(view.groups[1].files[0].lines[0].setting.doubts_words, None);
    }

    #[test]
    fn a_search_marks_lines_and_never_finds_a_hidden_value() {
        let found = |text: &str| -> Vec<String> {
            view(&Reveal::None).search(Some(text.to_string())).groups[0]
                .files
                .iter()
                .flat_map(|file| &file.lines)
                .filter(|line| line.matches)
                .map(|line| line.name.to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(found("extra"), ["EXTRA", "EXTRA"]);
        // By value, in a file that isn't read too.
        assert_eq!(found("nano"), ["EDITOR"]);
        assert_eq!(found("fixture-secret"), [""; 0]);
        assert_eq!(found("api_token"), ["API_TOKEN"]);
    }

    #[test]
    fn a_search_reaches_the_files_a_file_reads() {
        let mut profile = file("/home/u/.profile", ". ~/.bashrc\n", None);
        profile.sources.push(Source {
            line: 1,
            written: b"~/.bashrc".to_vec(),
            path: RawText::from("/home/u/.bashrc"),
            outcome: Sourced::Followed,
            file: Some(file("/home/u/.bashrc", "export A=1\nexport B=2\n", None)),
        });
        let group = Group {
            files: vec![profile],
            notes: Vec::new(),
        };
        let view = build(
            &[(Reader::LoginShell, group)],
            &[],
            &Reveal::None,
            Path::new("/home/u"),
            None,
            &owner,
        );
        // It sets something through ~/.bashrc, so it isn't folded away.
        assert!(view.groups[0].set_nothing.is_empty());
        let view = view.search(Some("b".to_string()));
        let lines = &view.groups[0].files[0].sourced[0].file.lines;
        assert_eq!([lines[0].matches, lines[1].matches], [false, true]);
    }

    #[test]
    fn files_that_set_nothing_are_counted_by_run() {
        let nothing = |path: &str| file(path, "echo\n", None);
        // Reads a file whose path isn't known, so it may set something.
        let mut unsure = nothing("/d");
        unsure.sources.push(Source {
            line: 1,
            written: b"$X".to_vec(),
            path: RawText::from("$X"),
            outcome: Sourced::PathNotKnown,
            file: None,
        });
        let group = Group {
            files: vec![
                nothing("/a"),
                nothing("/b"),
                file("/c", "export C=1\n", None),
                nothing("/c2"),
                unsure,
                file("/e", "", Some(SkipReason::TurnedOff)),
            ],
            notes: Vec::new(),
        };
        let view = build(
            &[(Reader::LoginShell, group)],
            &[],
            &Reveal::None,
            Path::new("/home/u"),
            None,
            &owner,
        );
        let runs: Vec<(usize, usize, &str)> = view.groups[0]
            .set_nothing
            .iter()
            .map(|run| (run.fact.first, run.fact.count, run.words.as_str()))
            .collect();
        assert_eq!(
            runs,
            [
                (0, 2, "2 files that set nothing"),
                (3, 1, "1 file that sets nothing")
            ]
        );
    }

    #[test]
    fn the_json_says_its_format_and_view() {
        let json = serde_json::to_value(view(&Reveal::None)).unwrap();
        assert_eq!(json["format"], FORMAT);
        assert_eq!(json["view"], "startup-files");
        assert_eq!(json["groups"][0]["reader"]["fact"], "LoginShell");
        let extra = &json["groups"][0]["files"][0]["lines"][1];
        assert_eq!(extra["name"], "EXTRA");
        assert_eq!(extra["setting"]["doubts"][0]["fact"]["MayNotRun"], "If");
    }
}
