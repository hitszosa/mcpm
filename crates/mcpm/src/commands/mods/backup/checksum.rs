//! Multi-directory checksum dispatch with shared input and presentation policies.

use std::{io, num::NonZeroUsize, path::PathBuf};

use anyhow::{Context, Result, ensure};
use clap::Args;
use mcpm_backend::operations::mods::backup::{Checksum, ChecksumEvent, ChecksumInput};

use super::{DisplayArgs, input};
use crate::{display::backup::Presentation, help::Help};
use mcpm_rich::rich;

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "- [Console](important) (default in a terminal): prints directory, status, checksum, file count, and total content size; [--details](important) adds per-file fields.\n- [Raw](important) ([--raw](important) or redirected stdout): 2-column TSV ([directory](important), [checksum](important)), one row per directory. Failed directories emit an empty checksum column so multi-directory output stays aligned. [-H/--headers](important) prints the header row."
        ),
    )
    .section(
        "Input & Behavior",
        &rich!(
            "- Supply directories as positional arguments, one per nonblank stdin line, or both (at least one is required). Paths are literal and deduplicated in first-seen order.\n- Recursively hashes every regular file using backup checksum rules (empty directories are omitted; symbolic links and special files are rejected). Writes no backup or cache.\n- Directories run sequentially and continue after failures; [-p/--parallelism](important) bounds concurrent files within each directory (default: 10). Any failure exits non-zero with diagnostics on stderr."
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct ChecksumArgs {
    /// Directories; redirected stdin appends one directory per nonblank line.
    #[arg(value_name = "DIRECTORY", num_args = 0..)]
    directories: Vec<PathBuf>,
    /// Maximum concurrent files within each directory; use 1 for sequential processing.
    #[arg(short = 'p', long, value_name = "COUNT")]
    parallelism: Option<NonZeroUsize>,
    #[command(flatten)]
    display: DisplayArgs,
}

pub(super) async fn run(args: ChecksumArgs, context: &super::Context) -> Result<()> {
    let directories = input::directories(args.directories)?;
    let mut stream = context
        .executor()
        .await?
        .call::<Checksum>(ChecksumInput {
            directories,
            parallelism: args.parallelism,
        })
        .await?;
    let mut display = Presentation::new(
        io::stdout().lock(),
        args.display.details,
        args.display.headers,
    );
    let mut failed = None;
    while let Some(event) = stream.next().await {
        match event? {
            ChecksumEvent::Progress(event) => display.event(event.into())?,
            ChecksumEvent::Item { path, result } => {
                display.checksummed(&path, result.as_ref().ok())?;
                if let Err(error) = result {
                    crate::diagnostics::error(&error.into_inner());
                }
            }
            ChecksumEvent::Finished { failed: count } => failed = Some(count),
        }
    }
    let failed = failed.context("directory checksums ended without a summary")?;
    ensure!(
        failed == 0,
        "{failed} directory checksums could not be computed"
    );
    Ok(())
}
