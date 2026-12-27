//! `manifest check`: reads a platform manifest as the built-in ones are read and, with
//! fixtures, checks its claims against them (spec §3). For people writing manifests, so
//! its words are the manifest's own terms, in English (spec §3: like a compiler's errors).

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Context as _;
use enviromentat_collect_local::platform::{self, Claim, ManifestError, Platform};
use enviromentat_collect_local::startup::Places;
use enviromentat_view::Reveal;

/// Prints what was found, then, with fixtures and no problem, the startup-files view of
/// the tree read with this manifest's rules. Exit code 1 when anything was found.
pub fn check(file: &Path, fixtures: Option<&Path>) -> anyhow::Result<ExitCode> {
    let text =
        std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    let mut out = io::stdout().lock();
    let name = file.display();

    let platform = match Platform::load(&text) {
        Ok(platform) => platform,
        Err(ManifestError::Invalid(problems)) => {
            let count = problems.len();
            let s = if count == 1 { "" } else { "s" };
            writeln!(out, "{name}: {count} problem{s}")?;
            for problem in &problems {
                writeln!(out, "  - {problem}")?;
            }
            return Ok(ExitCode::FAILURE);
        }
        Err(error) => {
            writeln!(out, "{name}: not read: {error}")?;
            return Ok(ExitCode::FAILURE);
        }
    };
    let Some(fixtures) = fixtures else {
        writeln!(out, "{name}: loaded, no problems.")?;
        return Ok(ExitCode::SUCCESS);
    };

    // The fixtures' own layout (spec §13): the files under `tree/`.
    let tree: PathBuf = fixtures.join("tree");
    if !tree.is_dir() {
        writeln!(out, "{name}: loaded, but {} isn't a folder", tree.display())?;
        return Ok(ExitCode::FAILURE);
    }
    let claims = platform::check_against(&platform, &tree);
    if !claims.is_empty() {
        let count = claims.len();
        let s = if count == 1 { "" } else { "s" };
        writeln!(
            out,
            "{name}: loaded, but {} doesn't bear out {count} claim{s}:",
            tree.display()
        )?;
        for claim in &claims {
            writeln!(out, "  - {claim}")?;
            // What was found and what differs, in the not-supported page's words (spec §12).
            if let Claim::NotDetected(refused) = claim {
                for paragraph in enviromentat_words::what_was_found(refused) {
                    writeln!(out, "    {paragraph}")?;
                }
            }
        }
        return Ok(ExitCode::FAILURE);
    }

    writeln!(
        out,
        "{name}: loaded, no problems; its claims hold for {}.",
        tree.display()
    )?;
    writeln!(out)?;
    let home = platform::fixture_home(&tree);
    let places = Places::with_platform(tree, home, platform);
    let view = enviromentat_view::files::startup_files(&places, &Reveal::None);
    crate::files::write(&mut out, &view)?;
    out.flush()?;
    Ok(ExitCode::SUCCESS)
}
