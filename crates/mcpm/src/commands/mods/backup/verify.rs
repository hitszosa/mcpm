//! Multi-backup verification policy with shared literal path input and library validation.

use std::{io, num::NonZeroUsize, path::PathBuf};

use anyhow::{Context, Result, ensure};
use clap::{Args, builder::StyledStr};
use mcpm_backend::operations::mods::backup::{Verify, VerifyEvent, VerifyInput};
use mcpm_rich::rich;

use super::{DisplayArgs, input};
use crate::{display::backup::Presentation, help::Help};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Input",
        &rich!(
            "
            - Supply backup directory paths as arguments, one per nonblank stdin line, or both (at least one path is required).
            - Stdin paths are literal (spaces are preserved and shell quotes are not interpreted) and deduplicated in first-seen order.
            "
        ),
    )
    .section(
        "Verification",
        &rich!(
            "
            - Checks manifest format, checksum, complete `data/` file set, file sizes, and full BLAKE3 hashes without extracting or applying files.
            - Checks self-contained integrity without opening a cache: nonempty manifest-only backups fail because `data/` files are missing (even if `apply` could restore them from cache). Empty manifests do not require `data/`.
            - Backups run sequentially and continue after failures; `-p`/`--parallelism` limits concurrent files within each backup (default: `10`). Any failure exits non-zero with diagnostics on stderr.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): per-backup status, file count, total size (including manifest), and checksum; `--details` adds per-file fields.
            - [Raw](primary) (`--raw` or redirected stdout): 5-column TSV (`backup`, `status`, `files`, `size`, `checksum`), one row per backup in input order; unavailable fields are blank on failure. `-H`/`--headers` prints column names.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct VerifyArgs {
    /// Backup directories; redirected stdin appends one directory per nonblank line.
    #[arg(value_name = "BACKUP", num_args = 0..)]
    backups: Vec<PathBuf>,
    /// Maximum concurrent files within each backup; use 1 for sequential processing.
    #[arg(short = 'p', long, value_name = "COUNT")]
    parallelism: Option<NonZeroUsize>,
    #[command(flatten)]
    display: DisplayArgs,
}

pub(super) async fn run(args: VerifyArgs, context: &super::Context) -> Result<()> {
    let backups = input::directories(args.backups)?;
    let mut stream = context
        .executor()
        .await?
        .call::<Verify>(VerifyInput {
            backups,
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
            VerifyEvent::Progress(event) => display.event(event.into())?,
            VerifyEvent::Item { path, result } => {
                display.verified(&path, result.as_ref().ok())?;
                if let Err(error) = result {
                    crate::diagnostics::error(&error.into_inner());
                }
            }
            VerifyEvent::Finished { failed: count } => failed = Some(count),
        }
    }
    let failed = failed.context("backup verification ended without a summary")?;
    ensure!(failed == 0, "{failed} backups failed verification");
    Ok(())
}
