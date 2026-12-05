//! Inspect workspace changes without initializing the Mod directory or content cache.

use std::io::Write;

use anyhow::{Context as _, Result};
use clap::builder::StyledStr;
use mcpm_backend::operations::server::stash::{Status, StatusEvent, StatusInput};
use mcpm_rich::rich;

use super::{Context, options::WorkArgs};
use crate::{
    display::stash::{self, FileProgress},
    help::Help,
};

pub(super) async fn run(
    args: StatusArgs,
    context: &Context,
    mut out: &mut impl Write,
) -> Result<()> {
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
    stash::status(&mut out, &status, context.headers)?;
    Ok(())
}

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Compares all regular files in `mods/` against `HEAD` without verifying saved backup data.
            - `clean`, `modified` (added, removed, and changed paths), and `untracked` (no `HEAD` yet) all exit `0`.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary): human-readable workspace state and changed paths.
            - [Raw](primary) (`--raw` or redirected stdout): repeats workspace state and baseline fields per changed file; `clean` and `untracked` each emit one row.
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
