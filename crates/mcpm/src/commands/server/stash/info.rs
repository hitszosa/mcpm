//! Resolve selected stash details and capture manifests only when their fields are requested.

use std::io::Write;

use anyhow::Result;
use clap::builder::StyledStr;
use kacco::operations::server::stash::{Info, InfoInput};
use kacco_rich::rich;

use super::{Context, columns, input, query};
use crate::{
    commands::CommandOutcome,
    help::Help,
    output::{
        self, OUTPUT_OPTIONS_HEADING, OutputFormat, TsvHeaderArgs,
        server::stash::info as stash_info,
    },
};

pub(super) async fn run(
    info: InfoArgs,
    context: &Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let selectors = info.selection.read()?;
    let columns = info.columns.selected()?;
    let include_manifest = context.format == OutputFormat::Json
        || (info.details && context.format == OutputFormat::Console)
        || columns.iter().any(|column| column.needs_manifest());
    let result = context
        .executor
        .call::<Info>(InfoInput {
            path: context.path.clone(),
            selectors,
            include_manifest,
        })
        .await?;
    let mut errors = Vec::new();
    let head = query::observed_head(result.head, &mut errors);
    let mut entries = Vec::new();
    for entry in result.entries {
        match entry {
            Ok(entry) => entries.push(stash_info::Row {
                head: head.map(|head| head == Some(entry.stash.id)),
                stash: entry.stash,
                backup_path: entry.backup_path,
                manifest: entry.manifest,
            }),
            Err(error) => errors.push(error.into_inner()),
        }
    }
    let model = stash_info::Output {
        entries: &entries,
        columns: &columns,
        details: info.details,
    };
    output::render_table(out, &model, context.format, &columns, info.header.headers)?;
    out.flush()?;
    if let Some(error) = output::json::fold_errors(errors) {
        return Err(error);
    }
    Ok(CommandOutcome::Completed)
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
            - `--details` includes per-file manifest records in Console and populates `files` in JSON (ignored by TSV).
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): labeled fields; `--details` appends per-file manifest records.
            - [TSV](primary) (`--tsv` or redirected stdout default): tab-separated rows in column order; `-H`/`--headers` prints column names and `-C`/`--columns`/`--column` select columns.
            - [JSON](primary) (`--json`): JSON array of detailed snapshot objects (`checksum`, `file_count`, `size`; `files` populated only with `--details`).
            "
        ),
    );
    help.finish()
}

#[derive(Debug, clap::Args)]
#[command(after_help = after_help())]
pub(super) struct InfoArgs {
    #[command(flatten, next_help_heading = "Selection options")]
    selection: input::Multiple,
    #[command(flatten)]
    header: TsvHeaderArgs,
    #[command(flatten)]
    columns: columns::InfoColumns,
    /// Include per-file manifest records in Console and `files` in JSON; ignored by TSV.
    #[arg(long, help_heading = OUTPUT_OPTIONS_HEADING)]
    details: bool,
}
