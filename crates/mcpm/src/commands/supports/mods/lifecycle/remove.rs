//! Shared execution flow for `mods remove` (`rm`).

use std::{
    io::{self, Write},
    num::NonZeroUsize,
};

use anyhow::{Context, Result};
use clap::Args;
use kacco::operations::mods::{
    lifecycle::{
        LifecycleTarget,
        remove::{Input, Output as BackendOutput, Remove},
    },
    loading::{
        ScopeInput,
        selection::{Selection, SelectionInput},
    },
};
use kacco_exec::service::Executor;
use kacco_rich::rich;

use crate::{
    commands::{CommandOutcome, confirm, supports::mods::selection},
    display::{rich::line, style::OutputStyle},
    output::{
        self, OutputFormat, render_console_json,
        shared::mods::{
            enable::{
                Outcome, blocked_error, write_ignored_impacts_warning, write_impacts_stderr,
                write_nested_only_error,
            },
            remove::{Output, write_remove_all_warning},
        },
    },
};

/// Shared flags for `mods remove` (`rm`).
#[derive(Args, Debug)]
pub(in crate::commands) struct RemoveOptions {
    /// Confirm removing all mod files when -a/--all is used (required in non-interactive or JSON mode).
    #[arg(short = 'y', long)]
    pub(in crate::commands) yes: bool,
    /// Proceed despite dependency impacts (also satisfies -a/--all confirmation).
    #[arg(short = 'f', long)]
    pub(in crate::commands) force: bool,
    /// Preview planned removals and dependency impacts without deleting files.
    #[arg(short = 'n', long)]
    pub(in crate::commands) dry_run: bool,
    /// Maximum number of mod files identified concurrently during dependency impact analysis.
    #[arg(short = 'p', long, value_name = "COUNT")]
    pub(in crate::commands) parallelism: Option<NonZeroUsize>,
}

/// Runs `mod.remove` with optimistic single-pass execution and controlling-terminal confirmation.
pub(in crate::commands) async fn run(
    scope: ScopeInput,
    selected: Selection,
    options: RemoveOptions,
    format: OutputFormat,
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
        BackendOutput::Applied {
            directory,
            items,
            ignored_impacts,
        } => {
            if format != OutputFormat::Json {
                write_ignored_impacts_warning(
                    &ignored_impacts,
                    output::stderr_console_mode(),
                    &mut io::stderr().lock(),
                )
                .context("failed to write ignored dependency impacts")?;
            }
            let view = Output {
                outcome: Outcome::Applied,
                directory: Some(&directory),
                requires_confirm_all: false,
                items: &items,
                impacts: &[],
                ignored_impacts: &ignored_impacts,
                nested_only_matches: &[],
            };
            render_console_json(&mut io::stdout().lock(), &view, format)
                .context("failed to write mod removal output")?;
            Ok(CommandOutcome::Completed)
        }
        BackendOutput::DryRun {
            directory,
            items,
            impacts,
        } => {
            if format != OutputFormat::Json && !impacts.is_empty() {
                write_impacts_stderr(
                    &impacts,
                    "Dependency impacts detected (dry run):",
                    output::stderr_console_mode(),
                    &mut io::stderr().lock(),
                )
                .context("failed to write dependency impacts")?;
            }
            let view = Output {
                outcome: Outcome::DryRun,
                directory: Some(&directory),
                requires_confirm_all: false,
                items: &items,
                impacts: &impacts,
                ignored_impacts: &[],
                nested_only_matches: &[],
            };
            render_console_json(&mut io::stdout().lock(), &view, format)
                .context("failed to write mod removal output")?;
            Ok(CommandOutcome::Completed)
        }
        BackendOutput::NestedOnlyMatches { matches } => {
            if format == OutputFormat::Json {
                let view = Output {
                    outcome: Outcome::NestedOnlyMatches,
                    directory: None,
                    requires_confirm_all: false,
                    items: &[],
                    impacts: &[],
                    ignored_impacts: &[],
                    nested_only_matches: &matches,
                };
                output::json::write_value(&mut io::stdout().lock(), &view)
                    .context("failed to write mod removal JSON output")?;
            } else {
                write_nested_only_error(
                    &matches,
                    output::stderr_console_mode(),
                    &mut io::stderr().lock(),
                )
                .context("failed to write nested-only match diagnostic")?;
            }
            Ok(CommandOutcome::Exited(1))
        }
        BackendOutput::NeedsConfirmation {
            directory,
            remove_all,
            frozen,
            items,
            impacts,
        } => {
            if format == OutputFormat::Json {
                let view = Output {
                    outcome: Outcome::Blocked,
                    directory: Some(&directory),
                    requires_confirm_all: remove_all,
                    items: &items,
                    impacts: &impacts,
                    ignored_impacts: &[],
                    nested_only_matches: &[],
                };
                output::json::write_value(&mut io::stdout().lock(), &view)
                    .context("failed to write mod removal JSON output")?;
                return Ok(CommandOutcome::Exited(1));
            }
            if !impacts.is_empty() {
                write_impacts_stderr(
                    &impacts,
                    "Dependency impacts detected before remove:",
                    output::stderr_console_mode(),
                    &mut io::stderr().lock(),
                )
                .context("failed to write dependency impacts")?;
            }
            if !output::prompts_enabled() {
                return Err(blocked_error("remove", remove_all, &impacts));
            }
            if remove_all {
                write_remove_all_warning(
                    &directory,
                    &items,
                    output::stderr_console_mode(),
                    &mut io::stderr().lock(),
                )
                .context("failed to write remove-all warning")?;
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
                BackendOutput::Applied {
                    directory,
                    items,
                    ignored_impacts,
                } => {
                    let view = Output {
                        outcome: Outcome::Applied,
                        directory: Some(&directory),
                        requires_confirm_all: false,
                        items: &items,
                        impacts: &[],
                        ignored_impacts: &ignored_impacts,
                        nested_only_matches: &[],
                    };
                    render_console_json(&mut io::stdout().lock(), &view, format)
                        .context("failed to write mod removal output")?;
                    Ok(CommandOutcome::Completed)
                }
                BackendOutput::NestedOnlyMatches { matches } => {
                    write_nested_only_error(
                        &matches,
                        output::stderr_console_mode(),
                        &mut io::stderr().lock(),
                    )
                    .context("failed to write nested-only match diagnostic")?;
                    Ok(CommandOutcome::Exited(1))
                }
                BackendOutput::DryRun { .. } | BackendOutput::NeedsConfirmation { .. } => {
                    anyhow::bail!("unexpected response after confirmed mod remove")
                }
            }
        }
    }
}
