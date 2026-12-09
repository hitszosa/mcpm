//! Batch cache information queries from arguments and stdin with selectable detail fields.

use std::io::Write;

use anyhow::Result;
use clap::Args;
use kacco::operations::cache::{Info, InfoInput};
use kacco_rich::rich;

use super::{
    columns::{self, Columns},
    input::Inputs,
};
use crate::{
    commands::CommandOutcome,
    help::Help,
    output::{
        self, OutputFormat, ToConsole, ToTsv,
        cache::info::{self, DEFAULT_COLUMNS, Output, Row},
    },
};

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Selection",
        &rich!(
            "
            - `HASH` arguments and redirected stdin are combined (one complete BLAKE3 per nonblank line); duplicates are processed once in first-seen order.
            - `--all` selects the complete cache inventory in BLAKE3 order, including orphan metadata and invalid content types; conflicts with `HASH` arguments or nonblank stdin. An empty `--all` selection succeeds.
            "
        ),
    );
    help.section(
        "Output",
        &rich!(
            "
            - All columns are shown by default; `--columns`, `--column`, and `-C` select the same fields as `cache list`.
            - Console and JSON decode and include full metadata details; TSV lists comma-separated metadata names only without decoding their contents.
            - `sha256` is read from existing `meta` only when selected; this command never identifies or refreshes entries.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache info HASH`
            - `{tools} cache info --all -C BTM`
            - `printf '%s\\n' HASH1 HASH2 | {tools} cache info --tsv -H`
            - `{tools} cache info --json HASH`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): prints formatted fields and decoded metadata details.
            - [TSV](primary) (redirected stdout default, or `--tsv`): tab-separated rows; supports `-H`/`--headers`, `-C`, `--columns`, and `--column`.
            - [JSON](primary) (`--json`): JSON array of cache entry objects on stdout.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct InfoArgs {
    #[command(flatten)]
    inputs: Inputs,
    #[command(flatten)]
    columns: Columns,
}

pub(super) async fn run(
    args: InfoArgs,
    context: &super::Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let inputs = args.inputs.read()?;
    let columns = args.columns.selected(DEFAULT_COLUMNS);
    let options = columns::read_options(&columns, context.format);
    let mut stream = context
        .executor()
        .await?
        .call::<Info>(InfoInput {
            cache: context.cache.clone(),
            selection: inputs.into(),
            options,
        })
        .await?;
    if context.format == OutputFormat::Tsv {
        info::write_tsv_header(out, args.columns.headers(), &columns)?;
    }
    let console_mode = output::console_mode();
    let mut json_entries = Vec::new();
    let mut first = true;
    while let Some(observed) = stream.next().await {
        let observed = observed?;
        match context.format {
            OutputFormat::Json => {
                json_entries.push(observed);
            }
            OutputFormat::Console => {
                if !first {
                    writeln!(out)?;
                }
                Row {
                    entry: &observed,
                    columns: &columns,
                }
                .to_console(out, console_mode)?;
                out.flush()?;
                first = false;
            }
            OutputFormat::Tsv => {
                Row {
                    entry: &observed,
                    columns: &columns,
                }
                .to_tsv(out, &columns, false)?;
                out.flush()?;
                first = false;
            }
            OutputFormat::Tui => unreachable!("cache info does not support TUI"),
        }
    }
    if context.format == OutputFormat::Json {
        output::json::write_value(
            out,
            &Output {
                entries: &json_entries,
                columns: &columns,
                decoded_metadatas: options.metadata_details,
            },
        )?;
    }
    Ok(CommandOutcome::Completed)
}
