//! Rename one stash without changing its identity or workspace baseline.

use std::io::Write;

use anyhow::Result;
use clap::builder::StyledStr;
use mcpm_backend::operations::server::stash::{Rename, RenameInput};
use mcpm_rich::rich;

use super::{Context, input};
use crate::{display::stash, help::Help};

pub(super) async fn run(
    rename: RenameArgs,
    context: &Context,
    mut out: &mut impl Write,
) -> Result<()> {
    let stash = context
        .executor
        .call::<Rename>(RenameInput {
            path: context.path.clone(),
            selector: rename.selection.selector(),
            new_name: rename.new_name,
        })
        .await?;
    stash::operation(
        &mut out,
        "rename",
        Some(&stash),
        &stash.id.to_string(),
        "renamed",
        context.headers,
    )?;
    Ok(())
}

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Select one stash by `--name` or `--id` and provide the new name.
            - Changes only the stash name; UUID, creation time, backup, and `HEAD` remain unchanged.
            - Names must be unique; renaming to the existing name succeeds without writing.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!("`mcpm stash rename --name old-name new-name`"),
    );
    help.section(
        "Modes",
        &rich!("Console; Raw TSV with `--raw` or redirected stdout (`--headers` adds column names)."),
    );
    help.finish()
}

#[derive(Debug, clap::Args)]
#[command(after_help = after_help())]
pub(super) struct RenameArgs {
    #[command(flatten)]
    selection: input::Single,
    /// New unique exact name.
    new_name: String,
}
