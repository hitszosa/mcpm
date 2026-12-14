//! Cache inventory listing; only selected metadata columns trigger metadata decoding.

use std::io::Write;

use anyhow::Result;
use clap::Args;
use kacco::operations::cache::{Info, InfoInput, List, Selection};
use kacco_rich::rich;

use super::columns::{self, Columns};
use crate::{
    commands::CommandOutcome,
    help::{self, Help},
    output::{
        self, OutputFormat, ToConsole, ToTsv,
        cache::{
            list::{self, DEFAULT_COLUMNS, ListColumn, Output, Row},
            shared::CacheColumn,
        },
    },
};

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Output",
        &rich!(
            "
            - Shows only `blake3` by default; pass `--details` for all columns, or `-C` / `--column` / `--columns` to pick specific columns (explicit column selection takes precedence over `--details`).
            - The `metadatas` column shows full metadata details in Console and JSON (when selected), and comma-separated metadata names in TSV.
            - In interactive Console mode, prompts `Y/n` (default [Yes](primary)) before listing more than 80 entries (configurable in `frontend/cli.toml`).
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache list`
            - `{tools} cache list --details`
            - `{tools} cache list --tsv -H -C BSM`
            - `{tools} cache list --json --details`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): prints each selected field on its own line.
            - [TSV](primary) (redirected stdout default, or `--tsv`): tab-separated rows; supports `-H`/`--headers`, `-C`, `--columns`, and `--column`.
            - [JSON](primary) (`--json`): JSON array of cache entry objects on stdout.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct ListArgs {
    #[command(flatten)]
    columns: Columns,
    #[arg(
        long,
        help_heading = output::OUTPUT_OPTIONS_HEADING,
        help = help::inline(&rich!(
            "Select all columns by default; explicit column selection takes precedence"
        ))
    )]
    details: bool,
}

pub(super) async fn run(
    args: ListArgs,
    context: &super::Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let columns: Vec<ListColumn> = args.columns.selected(if args.details {
        &CacheColumn::ALL
    } else {
        DEFAULT_COLUMNS
    });
    let executor = context.executor().await?;
    let inventory = executor.call::<List>(context.cache.clone()).await?;
    if !crate::commands::confirm::reading(inventory.entries.len(), "cache entries")? {
        return Ok(CommandOutcome::Completed);
    }
    let console_mode = output::console_mode();
    let explicit_columns = args.columns.explicit() || args.details;
    match context.format {
        OutputFormat::Console if columns.len() == 1 => {
            list::write_console_single_header(out, columns[0], explicit_columns, console_mode)?;
        }
        OutputFormat::Tsv => {
            list::write_tsv_header(out, args.columns.headers(), &columns)?;
        }
        OutputFormat::Console | OutputFormat::Json => {}
        OutputFormat::Tui => unreachable!("cache list does not support TUI"),
    }
    let options = columns::read_options(&columns, context.format);
    let mut json_entries = Vec::new();
    let mut first = true;
    let mut render = |entry: kacco::operations::cache::Entry| -> Result<()> {
        match context.format {
            OutputFormat::Json => {
                json_entries.push(entry);
            }
            OutputFormat::Console => {
                if !first && columns.len() > 1 {
                    writeln!(out)?;
                }
                Row {
                    entry: &entry,
                    columns: &columns,
                }
                .to_console(out, console_mode)?;
                out.flush()?;
                first = false;
            }
            OutputFormat::Tsv => {
                Row {
                    entry: &entry,
                    columns: &columns,
                }
                .to_tsv(out, &columns, false)?;
                out.flush()?;
                first = false;
            }
            OutputFormat::Tui => unreachable!("cache list does not support TUI"),
        }
        Ok(())
    };
    if options.sha256 || (options.metadata && options.metadata_details) {
        let mut selected = context.cache.clone();
        selected.selection = kacco_lib::local::cache::mods::ModsCacheSelection::Directory {
            path: inventory.directory,
        };
        let mut stream = executor
            .call::<Info>(InfoInput {
                cache: selected,
                selection: Selection::Ids(
                    inventory
                        .entries
                        .into_iter()
                        .map(|entry| entry.key)
                        .collect(),
                ),
                options,
            })
            .await?;
        while let Some(entry) = stream.next().await {
            render(entry?)?;
        }
    } else {
        let include_meta_names = options.metadata || context.format == OutputFormat::Json;
        for entry in inventory.entries {
            render(entry.into_entry(include_meta_names)?)?;
        }
    }
    if context.format == OutputFormat::Json {
        output::json::write_value(
            out,
            &Output {
                entries: &json_entries,
                columns: &columns,
                explicit_columns,
                decoded_metadatas: options.metadata_details,
            },
        )?;
    }
    Ok(CommandOutcome::Completed)
}
