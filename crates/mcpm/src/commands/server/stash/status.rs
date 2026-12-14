//! Inspect workspace changes without initializing the Mod directory or content cache.

use std::io::Write;

use anyhow::{Context as _, Result};
use clap::builder::StyledStr;
use kacco::operations::server::stash::{Status, StatusEvent, StatusInput};
use kacco_rich::rich;

use super::{Context, options::WorkArgs};
use crate::{
    commands::CommandOutcome,
    help::Help,
    output::{
        self,
        server::stash::{shared::FileProgress, status as stash_status},
    },
};

pub(super) async fn run(
    args: StatusArgs,
    context: &Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let mut stream = context
        .executor
        .call::<Status>(StatusInput {
            path: context.path.clone(),
            parallelism: args.work.parallelism,
        })
        .await?;
    let mut progress = FileProgress::default();
    let mut result = None;
    while let Some(event) = stream.next().await {
        match event? {
            StatusEvent::Progress(event) => progress.event(event),
            StatusEvent::Status(status) => result = Some(status),
        }
    }
    progress.clear();
    let status = result.context("stash status stream ended without its result")?;
    let model = stash_status::Output { status: &status };
    output::render_console_json(out, &model, context.format)?;
    Ok(CommandOutcome::Completed)
}

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Compares all regular files in `mods/` against `HEAD` without verifying saved backup data.
            - `clean`, `modified` (added, removed, and modified paths), and `untracked` (no `HEAD` yet) all exit `0`.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (TTY and non-TTY default): workspace state, `HEAD` metadata, checksums, and per-file sizes and BLAKE3 digests.
            - [JSON](primary) (`--json`): JSON object with `state`, `head`, `expected_checksum`, `actual_checksum`, and `differences`.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, clap::Args)]
#[command(after_help = after_help())]
pub(super) struct StatusArgs {
    #[command(flatten)]
    work: WorkArgs,
}
