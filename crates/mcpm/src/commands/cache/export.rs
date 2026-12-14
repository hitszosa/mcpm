//! Ordered export of one cached object's bytes to absent destination files.

use std::{io::Write, path::PathBuf};

use anyhow::Result;
use clap::Args;
use kacco::operations::cache::{Export, ExportInput};
use kacco_lib::local::cache::hash::Blake3Hash;
use kacco_rich::rich;

use crate::{
    commands::{CommandOutcome, cache_support::FileStrategy},
    help::{self, Help},
    output::{
        self, OutputFormat, ToConsole,
        cache::export::{Output, Receipt},
    },
};

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Destinations are processed in input order; the first failure stops processing while completed exports remain.
            - Never overwrites existing files or creates missing parent directories.
            - Verifies cached bytes against `HASH` (BLAKE3) without requiring metadata.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache export HASH ./mods/sodium.jar`
            - `{tools} cache export --mode prefer-hard-link HASH ./a.jar ./b.jar`
            - `{tools} cache export --json HASH ./mods/sodium.jar`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal and redirected default): prints each exported object and destination immediately as it completes.
            - [JSON](primary) (`--json`): JSON array of export receipt objects on stdout.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct ExportArgs {
    /// Complete BLAKE3 ID of the cached object to export.
    #[arg(value_name = "HASH")]
    id: Blake3Hash,
    /// Absent destination file paths on the selected host.
    #[arg(required = true, num_args = 1.., value_name = "PATH")]
    destinations: Vec<PathBuf>,
    #[arg(
        long,
        value_enum,
        help = help::inline(&rich!(
            "Transfer strategy: `copy` (default from `cache.toml`), `hard-link`, or `prefer-hard-link`"
        ))
    )]
    mode: Option<FileStrategy>,
}

pub(super) async fn run(
    args: ExportArgs,
    context: &super::Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let mut stream = context
        .executor()
        .await?
        .call::<Export>(ExportInput {
            cache: context.cache.clone(),
            id: args.id,
            destinations: args.destinations,
            mode: args.mode.map(Into::into),
        })
        .await?;
    let mut receipts = Vec::new();
    let mode = output::console_mode();
    while let Some(receipt) = stream.next().await {
        let receipt = receipt?;
        match context.format {
            OutputFormat::Json => receipts.push(receipt),
            OutputFormat::Console => {
                Receipt { receipt: &receipt }.to_console(out, mode)?;
                out.flush()?;
            }
            OutputFormat::Tsv | OutputFormat::Tui => {
                unreachable!("cache export supports only Console and JSON")
            }
        }
    }
    if context.format == OutputFormat::Json {
        output::json::write_value(
            out,
            &Output {
                receipts: &receipts,
            },
        )?;
    }
    Ok(CommandOutcome::Completed)
}
