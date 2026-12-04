//! Shared execution flow for `mods remove` (`rm`).

use std::{io, num::NonZeroUsize};

use anyhow::Result;
use clap::Args;
use mcpm_backend::operations::mods::{
    lifecycle::{
        LifecycleTarget,
        remove::{Input, Output, Remove},
    },
    loading::{
        ScopeInput,
        selection::{Selection, SelectionInput},
    },
};
use mcpm_exec::service::Executor;
use mcpm_rich::rich;

use crate::{
    commands::{CommandOutcome, confirm, supports::mods::selection},
    display::{mod_lifecycle, rich::line, style::OutputStyle},
    terminal,
};

/// Shared flags for `mods remove` (`rm`).
#[derive(Args, Debug)]
pub(in crate::commands) struct RemoveOptions {
    /// Confirm removing all mod files when -a/--all is used (required in Raw or non-interactive mode).
    #[arg(short = 'y', long)]
    pub(in crate::commands) yes: bool,
    /// Proceed despite dependency impacts (also satisfies -a/--all confirmation).
    #[arg(short = 'f', long)]
    pub(in crate::commands) force: bool,
    /// Preview planned removals and dependency impacts without deleting files.
    #[arg(short = 'n', long)]
    pub(in crate::commands) dry_run: bool,
    /// Include column names in Raw TSV output; ignored in Console.
    #[arg(short = 'H', long)]
    pub(in crate::commands) headers: bool,
    /// Maximum number of mod files identified concurrently during dependency impact analysis.
    #[arg(short = 'p', long, value_name = "COUNT")]
    pub(in crate::commands) parallelism: Option<NonZeroUsize>,
}

/// Runs `mod.remove` with optimistic single-pass execution and controlling-terminal confirmation.
pub(in crate::commands) async fn run(
    scope: ScopeInput,
    selected: Selection,
    options: RemoveOptions,
    executor: &Executor,
) -> Result<CommandOutcome> {
    selection::ensure_non_empty(&selected)?;
    let parallelism = options.parallelism.map(NonZeroUsize::get);

    let first = executor
        .call::<Remove>(Input {
            scope: scope.clone(),
            target: LifecycleTarget::Selection(SelectionInput::from_selection(selected)?),
            confirm_all: options.yes || options.force,
            allow_impacts: options.force,
            dry_run: options.dry_run,
            parallelism,
        })
        .await?;

    match first {
        Output::Applied {
            items,
            ignored_impacts,
            ..
        } => {
            mod_lifecycle::write_ignored_impacts_warning(
                &ignored_impacts,
                &mut io::stderr().lock(),
            )?;
            mod_lifecycle::write_remove_output(
                &items,
                false,
                options.headers,
                &mut io::stdout().lock(),
            )?;
            Ok(CommandOutcome::Completed)
        }
        Output::DryRun { items, impacts, .. } => {
            if !impacts.is_empty() {
                mod_lifecycle::write_impacts_stderr(
                    &impacts,
                    "Dependency impacts detected (dry run):",
                    &mut io::stderr().lock(),
                )?;
            }
            mod_lifecycle::write_remove_output(
                &items,
                true,
                options.headers,
                &mut io::stdout().lock(),
            )?;
            Ok(CommandOutcome::Completed)
        }
        Output::NestedOnlyMatches { matches } => {
            mod_lifecycle::write_nested_only_error(&matches, &mut io::stderr().lock())?;
            Ok(CommandOutcome::Exited(1))
        }
        Output::NeedsConfirmation {
            directory,
            remove_all,
            frozen,
            items,
            impacts,
        } => {
            if !impacts.is_empty() {
                mod_lifecycle::write_impacts_stderr(
                    &impacts,
                    "Dependency impacts detected before remove:",
                    &mut io::stderr().lock(),
                )?;
            }
            if !(terminal::stdout_is_tty() && terminal::stderr_is_tty()) {
                return Err(mod_lifecycle::blocked_error(
                    "remove", remove_all, &impacts,
                ));
            }
            if remove_all {
                mod_lifecycle::write_remove_all_warning(
                    &directory,
                    &items,
                    &mut io::stderr().lock(),
                )?;
            }
            let question = if remove_all {
                rich!("Remove all listed mod files?")
            } else {
                rich!("Continue and remove anyway?")
            };
            let confirmed = confirm::prompt_yes_no_tty(&question, "mod removal confirmation")?;
            if !confirmed {
                let style = OutputStyle::stderr();
                let mut stderr = io::stderr().lock();
                use std::io::Write as _;
                writeln!(
                    stderr,
                    "{}",
                    line(&rich!("[Cancelled; no files were removed.](muted)"), &style)
                )?;
                return Ok(CommandOutcome::Exited(1));
            }

            let second = executor
                .call::<Remove>(Input {
                    scope,
                    target: LifecycleTarget::Frozen(frozen),
                    confirm_all: true,
                    allow_impacts: true,
                    dry_run: false,
                    parallelism,
                })
                .await?;

            match second {
                Output::Applied { items, .. } => {
                    mod_lifecycle::write_remove_output(
                        &items,
                        false,
                        options.headers,
                        &mut io::stdout().lock(),
                    )?;
                    Ok(CommandOutcome::Completed)
                }
                Output::NestedOnlyMatches { matches } => {
                    mod_lifecycle::write_nested_only_error(&matches, &mut io::stderr().lock())?;
                    Ok(CommandOutcome::Exited(1))
                }
                Output::DryRun { .. } | Output::NeedsConfirmation { .. } => {
                    anyhow::bail!("unexpected response after confirmed mod remove")
                }
            }
        }
    }
}
