//! Save a changed workspace, publish its stash and report both publication and cleanup failures.

use std::io::Write;

use anyhow::{Context as _, Result};
use clap::builder::StyledStr;
use mcpm_backend::operations::server::stash::{Create, CreateEvent, CreateInput};
use mcpm_rich::rich;

use super::{Context, options::WorkArgs};
use crate::{
    display::stash::{self, FileProgress},
    help::Help,
};

pub(super) async fn run(
    create: CreateArgs,
    context: &Context,
    mut out: &mut impl Write,
) -> Result<()> {
    let mut stream = context
        .executor
        .call::<Create>(CreateInput {
            path: context.path.clone(),
            name: create.name,
            parallelism: create.work.parallelism,
        })
        .await?;
    let mut progress = FileProgress::default();
    let mut created = None;
    while let Some(event) = stream.next().await {
        match event? {
            CreateEvent::Progress(event) => progress.event(event),
            CreateEvent::Created(stash) => created = Some(stash),
        }
    }
    progress.clear();
    let stash = created.context("stash create stream ended without its result")?;
    stash::operation(
        &mut out,
        "create",
        Some(&stash),
        &stash.id.to_string(),
        "created",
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
            - Saves the current `mods/` directory as a new snapshot and advances `HEAD` to it without modifying `mods/`.
            - Refuses when `mods/` has no changes relative to `HEAD`.
            - Names are unique, exact, and case-sensitive.
            - Stores a backup manifest and keeps file contents in the server-local stash cache.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!("`mcpm stash create before-update`"),
    );
    help.section(
        "Modes",
        &rich!("Console; Raw TSV with `--raw` or redirected stdout (`--headers` adds column names)."),
    );
    help.finish()
}

#[derive(Debug, clap::Args)]
#[command(after_help = after_help())]
pub(super) struct CreateArgs {
    /// Unique exact stash name.
    name: String,
    #[command(flatten)]
    work: WorkArgs,
}
