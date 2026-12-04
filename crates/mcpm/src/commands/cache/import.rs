//! Ordered content import; no Mod metadata is read, calculated or published.

use crate::{
    commands::cache_support::FileStrategy,
    help::{self, Help},
};
use anyhow::Result;
use clap::Args;
use mcpm_backend::operations::cache::{Import, ImportInput};
use mcpm_rich::rich;
use std::{io::Write, path::PathBuf};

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
) -> Result<()> {
    let mut stream = context
        .executor()
        .await?
        .call::<Import>(ImportInput {
            cache: context.cache.clone(),
            paths: args.paths,
            mode: args.mode.map(Into::into),
        })
        .await?;
    let mut first = true;
    while let Some(receipt) = stream.next().await {
        let receipt = receipt?;
        crate::display::cache::operations::imported(
            out,
            &receipt.file,
            mcpm_lib::local::cache::ImportOutcome {
                key: receipt.id,
                published: receipt.published,
                method: receipt.method.map(Into::into),
            },
            context.headers && first,
        )?;
        out.flush()?;
        first = false;
    }
    Ok(())
}
