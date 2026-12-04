//! Resolve selected stash details and capture manifests only when their fields are requested.

use std::io::Write;

use anyhow::{Result, ensure};
use clap::builder::StyledStr;
use mcpm_backend::operations::server::stash::{Info, InfoInput};
use mcpm_rich::rich;

use super::{Context, columns, input, query};
use crate::{display::stash, help::Help};

pub(super) async fn run(info: InfoArgs, context: &Context, mut out: &mut impl Write) -> Result<()> {
    let selectors = info.selection.read()?;
    let columns = info.columns.selected()?;
    let include_manifest = (info.details && crate::terminal::stdout_is_tty())
        || columns.iter().any(|column| column.needs_manifest());
    let result = context
        .executor
        .call::<Info>(InfoInput {
            path: context.path.clone(),
            selectors,
            include_manifest,
        })
        .await?;
    let mut failures = 0;
    let head = query::observed_head(result.head, &mut failures);
    let mut entries = Vec::new();
    for result in result.entries {
        match result {
            Ok(entry) => entries.push(stash::Entry {
                head: head.map(|head| head == Some(entry.stash.id)),
                stash: entry.stash,
                backup: entry.backup_path,
                manifest: entry.manifest,
            }),
            Err(error) => query::report(error, &mut failures),
        }
    }
    stash::entries(
        &mut out,
        &entries,
        &columns,
        context.headers,
        info.details,
        true,
    )?;
    ensure!(failures == 0, "{failures} stash queries failed");
    Ok(())
}

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Selection",
        &rich!(
            "
            - Accepts repeated `--name`/`--id`, comma-separated `--names`/`--ids`, and typed stdin (`--input name` or `--input id`).
            - Duplicate selectors resolving to the same stash are deduplicated while preserving input order.
            "
        ),
    );
    help.section(
        "Behavior",
        &rich!(
            "
            - Reads selected stash indices and manifests without verifying backup file contents.
            - Explicit columns replace the default full column set (`name`, `id`, `time`, `head`, `backup`, `path`, `checksum`, `files`, `size`).
            - `--details` appends per-file manifest records in Console mode only and does not change selected summary fields.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!("Console; Raw TSV with `--raw` or redirected stdout (`--headers` adds column names)."),
    );
    help.finish()
}

#[derive(Debug, clap::Args)]
#[command(after_help = after_help())]
pub(super) struct InfoArgs {
    #[command(flatten, next_help_heading = "Selection options")]
    selection: input::Multiple,
    #[command(flatten, next_help_heading = "Output options")]
    columns: columns::InfoColumns,
    /// Append per-file manifest records in Console only; does not change selected summary fields.
    #[arg(long, help_heading = "Output options")]
    details: bool,
}
