//! Consume host switch progress and render the committed result; force and HEAD stay in the backend.

use std::io::Write;

use anyhow::{Context as _, Result};
use clap::builder::StyledStr;
use mcpm_backend::operations::server::stash::{Switch, SwitchEvent, SwitchInput};
use mcpm_rich::rich;

use super::{Context, input, options::WorkArgs};
use crate::{
    display::stash::{self, FileProgress},
    help::Help,
};

pub(super) async fn run(
    switch: SwitchArgs,
    context: &Context,
    mut out: &mut impl Write,
) -> Result<()> {
    let mut stream = context
        .executor
        .call::<Switch>(SwitchInput {
            path: context.path.clone(),
            selector: switch.selection.selector(),
            force: switch.force,
            parallelism: switch.work.parallelism,
        })
        .await?;
    let mut progress = FileProgress::default();
    let mut outcome = None;
    while let Some(event) = stream.next().await {
        match event? {
            SwitchEvent::Progress(event) => progress.event(event),
            SwitchEvent::Switched { stash, changed } => outcome = Some((stash, changed)),
        }
    }
    progress.clear();
    let (snapshot, changed) = outcome.context("stash switch stream ended without its result")?;
    stash::operation(
        &mut out,
        "switch",
        Some(&snapshot),
        &snapshot.id.to_string(),
        if changed { "switched" } else { "unchanged" },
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
            - Always fully verifies the target backup and any required server-local stash cache contents before checking `mods/`, including with `--force` and when selecting `HEAD`.
            - Refuses modified or untracked workspaces unless `--force` is passed to [discard local changes without creating an automatic backup](warning).
            - Replaces the entire `mods/` directory by copying snapshot files and removing extra files.
            - Advances `HEAD` only after applying the snapshot succeeds.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            `mcpm stash switch --name before-update`

            `mcpm stash switch --name before-update --force`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!("Console; Raw TSV with `--raw` or redirected stdout (`--headers` adds column names)."),
    );
    help.finish()
}

#[derive(Debug, clap::Args)]
#[command(after_help = after_help())]
pub(super) struct SwitchArgs {
    #[command(flatten)]
    selection: input::Single,
    /// Discard modified or untracked contents; never bypasses verification or check errors.
    #[arg(long)]
    force: bool,
    #[command(flatten)]
    work: WorkArgs,
}
