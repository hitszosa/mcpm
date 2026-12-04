//! Multi-backup deletion dispatch with shared input policy and independent diagnostics.

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result, ensure};
use clap::{Args, builder::StyledStr};
use mcpm_backend::operations::mods::backup::{Delete, DeleteEvent, DeleteInput};
use mcpm_rich::rich;

use super::input;
use crate::help::Help;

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
        "Deletion",
        &rich!(
            "
            - Deletes the entire backup directory, including `data/` and `manifest.mcbackup`, without opening any cache.
            - Requires a valid manifest and rejects unrelated top-level entries or symbolic-link roots; `data/` need not pass verification and may be missing. All entries inside `data/` are removed, and symbolic links inside it are unlinked without following targets.
            - Only backup directory protection is temporarily relaxed; cached content and other hard links keep their permissions. [An I/O failure may leave a partially deleted backup](warning).
            - Backups run sequentially and continue after individual failures; any failure exits non-zero with diagnostics on stderr.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): per-backup deletion status.
            - [Raw](primary) (`--raw` or redirected stdout): 2-column TSV (`backup`, `status` as `deleted` or `failed`), one row per backup. `-H`/`--headers` prints column names.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct DeleteArgs {
    /// Backup directories; redirected stdin appends one directory per nonblank line.
    #[arg(value_name = "BACKUP", num_args = 0..)]
    backups: Vec<PathBuf>,
    /// Include the header in Raw TSV output; ignored by Console.
    #[arg(short = 'H', long)]
    headers: bool,
}

pub(super) async fn run(args: DeleteArgs, context: &super::Context) -> Result<()> {
    let backups = input::directories(args.backups)?;
    let mut stream = context
        .executor()
        .await?
        .call::<Delete>(DeleteInput { backups })
        .await?;
    let mut output = io::stdout().lock();
    let mut failed = None;
    let mut first = true;
    while let Some(event) = stream.next().await {
        match event? {
            DeleteEvent::Item { path, result } => {
                crate::display::backup::deletion_result(
                    &mut output,
                    &path,
                    result.is_ok(),
                    args.headers && first,
                )?;
                first = false;
                output.flush()?;
                if let Err(error) = result {
                    crate::diagnostics::error(&error.into_inner());
                }
            }
            DeleteEvent::Finished { failed: count } => failed = Some(count),
        }
    }
    let failed = failed.context("backup deletion ended without a summary")?;
    ensure!(failed == 0, "{failed} backups could not be deleted");
    Ok(())
}
