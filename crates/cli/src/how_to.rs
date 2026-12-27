//! The text form of how to change a setting (spec §10): the view's steps, numbered, with what
//! is to be copied set apart, then the background.

use std::io::{self, Write};

use enviromentat_view::Worded;
use enviromentat_view::how_to::{HowToView, Point};
use enviromentat_words::label;

use crate::text::escape;

pub fn write(out: &mut impl Write, view: &HowToView) -> io::Result<()> {
    if let Some(why) = &view.refused {
        return writeln!(out, "{}", escape(&why.words));
    }
    let is_secret = view.check_first.iter().any(|point| {
        point.fact == Point::Check(enviromentat_core::how_to::checks::Check::MayBeSecret)
    });
    if !view.check_first.is_empty() {
        writeln!(out, "Check first")?;
        list(out, &view.check_first)?;
        if is_secret {
            writeln!(out, "  - {}", label("how-may-be-secret-history"))?;
        }
        writeln!(out)?;
    }
    if let Some(heading) = &view.heading {
        writeln!(out, "{}", escape(&heading.words))?;
    }
    for (index, step) in view.steps.iter().enumerate() {
        // A blank line sets the steps off from the title, and from a line to copy.
        if index == 0 || view.steps[index - 1].copy.is_some() {
            writeln!(out)?;
        }
        writeln!(out, "  {}. {}", index + 1, escape(&step.todo.words))?;
        if let Some(note) = &step.note {
            writeln!(out, "     {}", escape(note))?;
        }
        if let Some(line) = &step.copy {
            // As bytes: a value that isn't UTF-8 has to come out as it is. It holds no
            // control character, which is refused.
            write!(out, "\n         ")?;
            out.write_all(line.text.as_bytes())?;
            writeln!(out)?;
            if line.masked {
                writeln!(
                    out,
                    "\n     The value is masked. Use --reveal to show the whole line."
                )?;
            }
        }
    }
    // The CLI can't fold what is worth knowing, so it goes on in the same list.
    if !view.then.is_empty() || !view.worth_knowing.is_empty() {
        writeln!(out, "\n{}", label("how-good-to-know"))?;
        list(out, &view.then)?;
        list(out, &view.worth_knowing)?;
    }
    Ok(())
}

fn list(out: &mut impl Write, points: &[Worded<Point>]) -> io::Result<()> {
    for point in points {
        writeln!(out, "  - {}", escape(&point.words))?;
    }
    Ok(())
}
