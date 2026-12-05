//! Batch cache information queries from arguments and stdin with selectable detail fields.

use std::io::Write;

use anyhow::Result;
use clap::Args;
use mcpm_backend::operations::cache::{Info, InfoInput};
use mcpm_rich::rich;

use super::{
    columns::{self, Columns},
    input::Inputs,
};
use crate::{
    display::cache::{self, Column},
    help::Help,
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
            - Console decodes and displays full metadata details; Raw lists metadata names only without decoding their contents.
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
            - `printf '%s\\n' HASH1 HASH2 | {tools} --raw cache --headers info`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default) and [Raw](primary) (TSV; `--raw` or redirected stdout; `--headers` adds a Raw header).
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
) -> Result<()> {
    let inputs = args.inputs.read()?;
    let columns = args.columns.selected(&Column::ALL);
    let mut stream = context
        .executor()
        .await?
        .call::<Info>(InfoInput {
            cache: context.cache.clone(),
            selection: inputs.into(),
            options: columns::read_options(&columns),
        })
        .await?;
    cache::headers(out, &columns, context.headers)?;
    let mut first = true;
    while let Some(observed) = stream.next().await {
        let observed = observed?;
        if !first && crate::terminal::stdout_is_tty() {
            writeln!(out)?;
        }
        cache::info(out, &observed, &columns)?;
        out.flush()?;
        first = false;
    }
    Ok(())
}
