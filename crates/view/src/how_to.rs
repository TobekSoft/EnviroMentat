//! How to change a setting (spec §10, `how-to`): what to write, in which file, whether it
//! wins and when it applies. In the order it is shown: what to look at first, the steps,
//! then what comes of it, then what is worth knowing.

use std::os::unix::ffi::OsStrExt as _;

use serde::{Deserialize, Serialize};

use enviromentat_collect_local::startup::{Places, how_to_sources};
use enviromentat_core::RawText;
use enviromentat_core::how_to::after::{After, Again, after};
use enviromentat_core::how_to::checks::{Check, checks};
use enviromentat_core::how_to::place::{Place, Sources, place};
use enviromentat_core::how_to::{Action, Asked, Do, Refused, is_bash_own, shell_line};
use enviromentat_core::lists::OnDisk;
use enviromentat_core::masking::MASK;
use enviromentat_core::model::{Location, NotChecked, Owner};
use enviromentat_core::problems::Grade;
use enviromentat_words as words;
use enviromentat_words::how_to::{self as say, WinsFor};

use crate::{FORMAT, Reveal, Worded, tilde};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HowToView {
    pub format: u32,
    /// Which view this is, for a reader of the JSON: always "how-to".
    pub view: String,
    pub asked: Asked,
    pub name: RawText,
    /// Why there is no answer; everything below is then empty.
    pub refused: Option<Worded<Refused>>,
    /// Likely mistakes in what was asked, and what would undo it: shown before the steps,
    /// since they come too late after them.
    pub check_first: Vec<Worded<Point>>,
    /// What the steps are for; with no steps, why there are none.
    pub heading: Option<Worded<Place>>,
    /// What to do, in order.
    pub steps: Vec<Step>,
    /// Whom it reaches, and whether it wins.
    pub then: Vec<Worded<Point>>,
    pub worth_knowing: Vec<Worded<Point>>,
    /// "Worth knowing (2)"; `None` when there is nothing.
    pub worth_knowing_words: Option<String>,
}

/// One step of the answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    #[serde(rename = "do")]
    pub todo: Worded<Do>,
    /// Help with doing it.
    pub note: Option<String>,
    /// The line to write or the command to run, set apart so it's easy to copy.
    pub copy: Option<Line>,
}

/// A line to write in a file, or to run in a terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub text: RawText,
    /// The value may be a secret and wasn't asked for: the mask stands in its place, so
    /// the line isn't one to copy.
    pub masked: bool,
}

/// One thing the answer says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Point {
    Check(Check),
    /// Lines of the same file that set the name, before the new one.
    AlsoSet(Vec<Location>),
    /// bash reads this file in place of `~/.profile`.
    LoginShellReads(RawText),
    /// A line read later undoes it everywhere.
    Later(Again),
    /// A line read later undoes it, in terminals only.
    InTerminals(Again),
    /// This script of the desktop's mentions the name.
    DesktopMentions(RawText),
    /// Nothing read later undoes it.
    Wins,
    /// It reaches everything the user runs.
    ForTheAccount,
    /// It is a setting of bash itself.
    ForBash,
    /// This `eval` may set anything.
    EvalNotChecked(Location),
    NotChecked(NotChecked),
    /// The files bash's Tab completion loads, said once for all of them.
    CompletionNotChecked(Vec<NotChecked>),
    DesktopNotChecked(RawText),
}

/// How to do `action`, from the files as they are.
pub fn how_to(places: &Places, action: &Action, reveal: &Reveal) -> HowToView {
    let home = RawText::from(places.home.as_os_str().as_bytes());
    let name = action.name();
    let mut view = HowToView {
        format: FORMAT,
        view: "how-to".to_string(),
        asked: action.asked(),
        name: name.clone(),
        refused: None,
        check_first: Vec::new(),
        heading: None,
        steps: Vec::new(),
        then: Vec::new(),
        worth_knowing: Vec::new(),
        worth_knowing_words: None,
    };
    let line = match shell_line(action, &home) {
        Ok(line) => line,
        Err(why) => {
            view.refused = Some(Worded {
                words: say::refused(why, name, &home),
                fact: why,
            });
            return view;
        }
    };

    let sources = how_to_sources(places);
    let folders = |path: &RawText| places.on_disk(path);
    let place = place(action, &sources, &folders);
    let checks = checks(action, &place, &sources, &folders);
    let after = after(action, &place, &sources, &folders);
    let hidden = checks.contains(&Check::MayBeSecret) && !reveal.shows(name);
    let folder = match action {
        Action::Add { folder, .. } => Some(folder),
        _ => None,
    };

    for check in checks {
        // The path to write instead holds the value.
        let check = match check {
            Check::KeptAsText { written, .. } if hidden => Check::KeptAsText {
                written,
                instead: home.clone(),
            },
            other => other,
        };
        let words = say::check(&check, name, folder, sources.desktop.is_some());
        // What to type is shown whole; a place is written with `~`.
        let words = match check {
            Check::KeptAsText { .. } => words,
            _ => tilde(words, &places.home),
        };
        let mild = matches!(&check, Check::Name(kind) if kind.grade() == Grade::WorthALook);
        let point = Worded {
            fact: Point::Check(check),
            words,
        };
        if mild {
            view.worth_knowing.push(point);
        } else {
            view.check_first.push(point);
        }
    }

    let system = matches!(&place, Place::EnvironmentD { at }
        if places.owner(&at.file) != Owner::Yours);
    let bash_own = is_bash_own(name);
    let desktop = sources.desktop.is_some();

    let to_write = match (hidden, action) {
        (true, Action::Set { name, .. }) => {
            let shown = Action::Set {
                name: name.clone(),
                value: RawText::from("x"),
            };
            // The line for another value, less that value: the same form, `export` or not.
            let form = shell_line(&shown, &home).unwrap_or_default();
            let before = form.as_bytes().strip_suffix(b"x").unwrap_or_default();
            Line {
                text: RawText::from([before, MASK.as_bytes()].concat()),
                masked: true,
            }
        }
        _ => Line {
            text: line,
            masked: false,
        },
    };
    view.steps = what_to_do(places, action, &place, &sources, system)
        .into_iter()
        .map(|todo| {
            let words = say::step(&todo, name, folder, desktop);
            let (words, note) = match &todo {
                // Whole: `~` means nothing in a file manager.
                Do::OpenFile(file) => {
                    let hidden_there = desktop && is_dot_file(file);
                    let note = hidden_there.then(|| words::label("how-step-open-hidden"));
                    (words, note)
                }
                Do::CreateFile(_) => (words, None),
                _ => (tilde(words, &places.home), None),
            };
            let copy = match &todo {
                Do::AddLine | Do::AddLineAbove(_) | Do::OnlyLine | Do::ChangeLine(_) => {
                    Some(to_write.clone())
                }
                Do::Check => Some(Line {
                    text: RawText::from(
                        [b"enviromentat show --terminal --filter ", name.as_bytes()].concat(),
                    ),
                    masked: false,
                }),
                _ => None,
            };
            Step {
                todo: Worded { fact: todo, words },
                note,
                copy,
            }
        })
        .collect();
    let heading = if view.steps.is_empty() {
        say::no_steps(&place, name)
    } else {
        say::title(action.asked(), name, folder, bash_own)
    };
    view.heading = Some(Worded {
        words: tilde(heading, &places.home),
        fact: place.clone(),
    });

    let mut say_so = Sayer {
        places,
        points: Vec::new(),
    };
    what_undoes_it(&mut say_so, action, &place, &sources, &after, system);
    let undone = !say_so.points.is_empty();
    view.check_first.append(&mut say_so.points);
    what_comes_of_it(&mut say_so, action, &place, desktop, undone);
    view.then = std::mem::take(&mut say_so.points);
    what_wasnt_checked(&mut say_so, name, &place, &sources, &after, system);
    view.worth_knowing.append(&mut say_so.points);
    if !view.worth_knowing.is_empty() {
        view.worth_knowing_words = Some(say::worth_knowing(view.worth_knowing.len()));
    }
    view
}

/// The steps, in the order they are done; none when there is nothing the user can change.
fn what_to_do(
    places: &Places,
    action: &Action,
    place: &Place,
    sources: &Sources,
    system: bool,
) -> Vec<Do> {
    let bash_own = is_bash_own(action.name());
    let mut steps = match place {
        Place::AtEnd { file, .. } if places.on_disk(file) == OnDisk::Missing => {
            vec![Do::CreateFile(file.clone()), Do::OnlyLine]
        }
        Place::AtEnd { file, above, .. } => {
            let add = match above {
                Some(at) => Do::AddLineAbove(at.clone()),
                None => Do::AddLine,
            };
            vec![Do::OpenFile(file.clone()), add]
        }
        Place::Change { at } => vec![Do::OpenFile(at.file.clone()), Do::ChangeLine(at.clone())],
        Place::EnvironmentD { .. } if system => return Vec::new(),
        Place::Delete { at } | Place::EnvironmentD { at } => {
            vec![Do::OpenFile(at.file.clone()), Do::DeleteLine(at.clone())]
        }
        Place::CreateFolder { at } => vec![Do::CreateFolder(at.clone())],
        Place::NotSet => return Vec::new(),
    };
    let deleted_in_bashrc = matches!(place, Place::Delete { at } if at.file == sources.bashrc);
    steps.push(if bash_own || deleted_in_bashrc {
        Do::OpenNewTerminal
    } else {
        Do::LogOutAndIn
    });
    // `show --terminal` lists neither bash's own settings, which aren't in the environment,
    // nor one that was removed.
    if !bash_own && action.asked() != Asked::Unset {
        steps.push(Do::Check);
    }
    steps
}

fn is_dot_file(file: &RawText) -> bool {
    file.as_bytes()
        .rsplit(|&b| b == b'/')
        .next()
        .is_some_and(|name| name.starts_with(b"."))
}

/// Whether only bash's Tab completion reads this file.
fn is_completion(file: &NotChecked) -> bool {
    !file.reached.is_empty()
        && file.reached.iter().all(|way| {
            way.last().is_some_and(|line| {
                line.file
                    .as_bytes()
                    .ends_with(b"/bash-completion/bash_completion")
            })
        })
}

/// Gathers points, each with its places written with `~`.
struct Sayer<'a> {
    places: &'a Places,
    points: Vec<Worded<Point>>,
}

impl Sayer<'_> {
    fn say(&mut self, fact: Point, words: String) {
        self.points.push(Worded {
            fact,
            words: tilde(words, &self.places.home),
        });
    }
}

/// What undoes it, wholly or in part: said before the steps, since it is too late after.
fn what_undoes_it(
    out: &mut Sayer,
    action: &Action,
    place: &Place,
    sources: &Sources,
    after: &After,
    system: bool,
) {
    let name = action.name();
    if matches!(
        place,
        Place::AtEnd { .. } | Place::Change { .. } | Place::CreateFolder { .. }
    ) && !is_bash_own(name)
        && let Some(instead) = &sources.instead
    {
        out.say(
            Point::LoginShellReads(instead.path.clone()),
            say::login_shell_reads(&instead.path, &sources.profile),
        );
    }
    if system {
        return;
    }
    for line in &after.later {
        let words = say::again(line, name, WinsFor::Everything);
        out.say(Point::Later(line.clone()), words);
    }
    let wins_for = if sources.desktop.is_some() {
        WinsFor::Terminals
    } else {
        WinsFor::LaterShells
    };
    for line in &after.terminals {
        let words = say::again(line, name, wins_for);
        out.say(Point::InTerminals(line.clone()), words);
    }
    for script in after.desktop.iter().flat_map(|d| &d.mentioned_in) {
        out.say(
            Point::DesktopMentions(script.clone()),
            say::desktop_mentions(script, name, &sources.profile),
        );
    }
}

/// Whom it reaches, and whether it wins.
fn what_comes_of_it(out: &mut Sayer, action: &Action, place: &Place, desktop: bool, undone: bool) {
    let (name, asked) = (action.name(), action.asked());
    let bash_own = is_bash_own(name);
    if let Place::AtEnd { also_set, .. } = place
        && !also_set.is_empty()
    {
        out.say(
            Point::AlsoSet(also_set.clone()),
            say::also_sets(also_set, name),
        );
    }
    if matches!(place, Place::AtEnd { .. } | Place::Change { .. }) {
        let fact = if bash_own {
            Point::ForBash
        } else {
            Point::ForTheAccount
        };
        out.say(fact, say::scope(asked, bash_own, desktop && !undone));
        if !undone {
            out.say(Point::Wins, say::wins(asked, name));
        }
    }
}

/// What is read later that the app couldn't look into.
fn what_wasnt_checked(
    out: &mut Sayer,
    name: &RawText,
    place: &Place,
    sources: &Sources,
    after: &After,
    system: bool,
) {
    // Nothing is changed, so nothing can undo it.
    if system || matches!(place, Place::NotSet) {
        return;
    }
    for at in &after.evals {
        let words = say::eval_not_checked(at, name);
        out.say(Point::EvalNotChecked(at.clone()), words);
    }
    let (completion, others): (Vec<_>, Vec<_>) = after
        .not_checked
        .iter()
        .partition(|file| is_completion(file));
    if !completion.is_empty() {
        out.say(
            Point::CompletionNotChecked(completion.into_iter().cloned().collect()),
            say::completion_not_checked(name),
        );
    }
    for file in others {
        out.say(Point::NotChecked(file.clone()), say::not_checked(file));
    }
    for file in after.desktop.iter().flat_map(|d| &d.not_checked) {
        out.say(
            Point::DesktopNotChecked(file.clone()),
            say::desktop_not_checked(file, &sources.profile),
        );
    }
}
