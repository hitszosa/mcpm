//! Consume host switch progress and render the committed result; force and HEAD stay in the backend.

use std::io::Write;

use anyhow::{Context as _, Result};
use clap::builder::StyledStr;
use kacco::operations::server::stash::{Switch, SwitchEvent, SwitchInput};
use kacco_rich::rich;

use super::{Context, input, options::WorkArgs};
use crate::{
    commands::CommandOutcome,
    help::Help,
    output::{
        self,
        server::stash::{shared::FileProgress, switch as stash_switch},
    },
};

pub(super) async fn run(
    switch: SwitchArgs,
    context: &Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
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
    let model = stash_switch::Output {
        stash: &snapshot,
        changed,
    };
    output::render_console_json(out, &model, context.format)?;
    Ok(CommandOutcome::Completed)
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
        &rich!(
            "
            - [Console](primary) (TTY and non-TTY default): operation, snapshot name, `switched`/`unchanged` status, and full identifiers in plain mode.
            - [JSON](primary) (`--json`): JSON object with `id`, `name`, `created_at`, `backup_id`, and `changed`.
            "
        ),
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
