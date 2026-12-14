//! Ordered content import; no Mod metadata is read, calculated or published.

use std::{io::Write, path::PathBuf};

use anyhow::Result;
use clap::Args;
use kacco::operations::cache::{Import, ImportInput};
use kacco_rich::rich;

use crate::{
    commands::{CommandOutcome, cache_support::FileStrategy},
    help::{self, Help},
    output::{
        self, OutputFormat, ToConsole,
        cache::import::{Output, Receipt},
    },
};

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Files are imported in input order; the first failure stops processing while completed writes remain.
            - Stores raw content only without computing `meta` or `ident` metadata.
            - [Hard links share read-only protection with the source file](warning); replace linked files rather than modifying them in place.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache import ./mods/sodium.jar`
            - `{tools} cache import --mode prefer-hard-link ./mods/*.jar`
            - `{tools} cache import --json ./mods/sodium.jar`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal and redirected default): prints each imported object and status immediately as it completes.
            - [JSON](primary) (`--json`): JSON array of import receipt objects on stdout.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct ImportArgs {
    /// Files to import on the selected host.
    #[arg(required = true, num_args = 1.., value_name = "PATH")]
    paths: Vec<PathBuf>,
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
    args: ImportArgs,
    context: &super::Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let mut stream = context
        .executor()
        .await?
        .call::<Import>(ImportInput {
            cache: context.cache.clone(),
            paths: args.paths,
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
                unreachable!("cache import supports only Console and JSON")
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
