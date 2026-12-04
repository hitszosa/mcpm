//! Cache inventory listing; only selected metadata columns trigger metadata decoding.

use std::io::Write;

use anyhow::Result;
use clap::Args;
use mcpm_backend::operations::cache::{Info, InfoInput, List, Selection};
use mcpm_rich::rich;

use super::columns::{self, Columns};
use crate::{
    display::cache::{self, Column},
    help::{self, Help},
    terminal,
};

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Output",
        &rich!(
            "
            - Shows only `blake3` by default; pass `--details` for all columns, or `-C` / `--column` / `--columns` to pick specific columns (explicit column selection takes precedence over `--details`).
            - The `metadatas` column shows full metadata details in Console and metadata names only in Raw.
            - In Console mode, prompts `Y/n` (default [Yes](primary)) before listing more than 80 entries (configurable in `frontend/cli.toml`).
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache list`
            - `{tools} cache list --details`
            - `{tools} --raw cache --headers list -C BSM`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): prints each selected field on its own line.
            - [Raw](primary) (TSV; `--raw` or redirected stdout): `--headers` adds a header row.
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
) -> Result<()> {
    let columns = args.columns.selected(if args.details {
        &Column::ALL
    } else {
        &[Column::Blake3]
    });
    let executor = context.executor().await?;
    let inventory = executor.call::<List>(context.cache.clone()).await?;
    if !crate::commands::confirm::reading(inventory.entries.len(), "cache entries")? {
        return Ok(());
    }
    if terminal::stdout_is_tty() && columns.len() == 1 {
        cache::single_header(out, columns[0], args.columns.explicit() || args.details)?;
    } else {
        cache::headers(out, &columns, context.headers)?;
    }
    let options = columns::read_options(&columns);
    let mut first = true;
    let mut render = |entry: &mcpm_backend::operations::cache::Entry| -> Result<()> {
        if !first && terminal::stdout_is_tty() && columns.len() > 1 {
            writeln!(out)?;
        }
        cache::list_entry(out, entry, &columns)?;
        out.flush()?;
        first = false;
        Ok(())
    };
    if options.sha256 || (options.metadata && options.metadata_details) {
        let mut selected = context.cache.clone();
        selected.selection = mcpm_lib::local::cache::mods::ModsCacheSelection::Directory {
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
            render(&entry?)?;
        }
    } else {
        for entry in inventory.entries {
            render(&entry.into_entry(options.metadata)?)?;
        }
    }
    Ok(())
}
