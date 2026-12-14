//! Rename one stash without changing its identity or workspace baseline.

use std::io::Write;

use anyhow::Result;
use clap::builder::StyledStr;
use kacco::operations::server::stash::{Rename, RenameInput};
use kacco_rich::rich;

use super::{Context, input};
use crate::{
    commands::CommandOutcome,
    help::Help,
    output::{self, server::stash::rename as stash_rename},
};

pub(super) async fn run(
    rename: RenameArgs,
    context: &Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let stash = context
        .executor
        .call::<Rename>(RenameInput {
            path: context.path.clone(),
            selector: rename.selection.selector(),
            new_name: rename.new_name,
        })
        .await?;
    let model = stash_rename::Output { stash: &stash };
    output::render_console_json(out, &model, context.format)?;
    Ok(CommandOutcome::Completed)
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
        &rich!(
            "
            - [Console](primary) (TTY and non-TTY default): operation, snapshot name, status, and full identifiers in plain mode.
            - [JSON](primary) (`--json`): JSON object with `id`, `name`, `created_at`, and `backup_id`.
            "
        ),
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
