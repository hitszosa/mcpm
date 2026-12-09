//! Multi-backup deletion dispatch with shared input policy and independent diagnostics.

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use kacco::operations::mods::backup::{Delete, DeleteEvent, DeleteInput};
use kacco_rich::rich;

use super::input;
use crate::{
    commands::CommandOutcome,
    diagnostics,
    help::Help,
    output::{self, OutputFormat, json, mods::backup::delete as delete_out},
};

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
            - Backups run sequentially and continue after individual failures; any failure exits `1`.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on TTY and non-TTY): per-backup deletion status; failure diagnostics are written to stderr.
            - [JSON](primary) (`--json`): JSON array of per-backup objects (`backup`, `status`, `error`); batch failures embed structured `error` in stdout with empty stderr.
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
}

pub(super) async fn run(args: DeleteArgs, context: &super::Context) -> Result<CommandOutcome> {
    let format = output::resolve("mods backup delete", delete_out::MODE)?;
    let backups = input::directories(args.backups)?;
    let mut stream = context
        .executor()
        .await?
        .call::<Delete>(DeleteInput { backups })
        .await?;

    let mut out = io::stdout().lock();
    let mut collected = Vec::new();
    let mut failed = None;
    let mut first = true;

    while let Some(event) = stream.next().await {
        match event? {
            DeleteEvent::Item { path, result } => match format {
                OutputFormat::Json => {
                    let (deleted, err_json) = match result {
                        Ok(()) => (true, None),
                        Err(error) => {
                            let inner = error.into_inner();
                            crate::logging::record_error(&inner);
                            (false, Some(diagnostics::to_error_json(&inner)))
                        }
                    };
                    collected.push((path, deleted, err_json));
                }
                OutputFormat::Console => {
                    let entry = delete_out::Entry {
                        path: &path,
                        deleted: result.is_ok(),
                        error_json: None,
                    };
                    entry.write_console(&mut out, output::console_mode(), first)?;
                    first = false;
                    out.flush()?;
                    if let Err(error) = result {
                        diagnostics::error(&error.into_inner());
                    }
                }
                OutputFormat::Tsv | OutputFormat::Tui => unreachable!("rejected by ModeSpec"),
            },
            DeleteEvent::Finished { failed: count } => failed = Some(count),
        }
    }

    let failed = failed.context("backup deletion ended without a summary")?;
    if format == OutputFormat::Json {
        let entries: Vec<_> = collected
            .iter()
            .map(|(path, deleted, error_json)| delete_out::Entry {
                path,
                deleted: *deleted,
                error_json: error_json.clone(),
            })
            .collect();
        let report = delete_out::Output { items: &entries };
        json::write_value(&mut out, &report)?;
        out.flush()?;
    }

    Ok(if failed == 0 {
        CommandOutcome::Completed
    } else {
        CommandOutcome::Exited(1)
    })
}
