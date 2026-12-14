//! Shared execution flow for `mods enable` and `mods disable`.

use std::{
    io::{self, Write},
    num::NonZeroUsize,
};

use anyhow::{Context, Result};
use clap::Args;
use kacco::operations::mods::{
    lifecycle::{
        LifecycleTarget,
        set_enabled::{Input, Output as BackendOutput, SetEnabled},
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
        shared::mods::enable::{
            Outcome, Output, blocked_error, write_ignored_impacts_warning, write_impacts_stderr,
            write_nested_only_error,
        },
    },
};

/// Shared flags for `mods enable` and `mods disable`.
#[derive(Args, Debug)]
pub(in crate::commands) struct SetEnabledOptions {
    /// Proceed despite dependency impacts and overwrite existing regular files at the destination path.
    #[arg(short = 'f', long)]
    pub(in crate::commands) force: bool,
    /// Preview planned state changes and dependency impacts without renaming files.
    #[arg(short = 'n', long)]
    pub(in crate::commands) dry_run: bool,
    /// Maximum number of mod files identified concurrently during dependency impact analysis.
    #[arg(short = 'p', long, value_name = "COUNT")]
    pub(in crate::commands) parallelism: Option<NonZeroUsize>,
}

/// Runs `mod.set_enabled` with optimistic single-pass execution and controlling-terminal confirmation.
pub(in crate::commands) async fn run(
    scope: ScopeInput,
    selected: Selection,
    enabled: bool,
    options: SetEnabledOptions,
    format: OutputFormat,
    executor: &Executor,
) -> Result<CommandOutcome> {
    selection::ensure_non_empty(&selected)?;
    let action = if enabled { "enable" } else { "disable" };
    let parallelism = options.parallelism.map(NonZeroUsize::get);

    let first = executor
        .call::<SetEnabled>(Input {
            scope: scope.clone(),
            target: LifecycleTarget::Selection(SelectionInput::from_selection(selected)?),
            enabled,
            force_overwrite: options.force,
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
                enabled,
                outcome: Outcome::Applied,
                directory: Some(&directory),
                items: &items,
                impacts: &[],
                ignored_impacts: &ignored_impacts,
                nested_only_matches: &[],
            };
            render_console_json(&mut io::stdout().lock(), &view, format)
                .context("failed to write mod enable/disable output")?;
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
                enabled,
                outcome: Outcome::DryRun,
                directory: Some(&directory),
                items: &items,
                impacts: &impacts,
                ignored_impacts: &[],
                nested_only_matches: &[],
            };
            render_console_json(&mut io::stdout().lock(), &view, format)
                .context("failed to write mod enable/disable output")?;
            Ok(CommandOutcome::Completed)
        }
        BackendOutput::NestedOnlyMatches { matches } => {
            if format == OutputFormat::Json {
                let view = Output {
                    enabled,
                    outcome: Outcome::NestedOnlyMatches,
                    directory: None,
                    items: &[],
                    impacts: &[],
                    ignored_impacts: &[],
                    nested_only_matches: &matches,
                };
                output::json::write_value(&mut io::stdout().lock(), &view)
                    .context("failed to write mod enable/disable JSON output")?;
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
            frozen,
            items,
            impacts,
        } => {
            if format == OutputFormat::Json {
                let view = Output {
                    enabled,
                    outcome: Outcome::Blocked,
                    directory: Some(&directory),
                    items: &items,
                    impacts: &impacts,
                    ignored_impacts: &[],
                    nested_only_matches: &[],
                };
                output::json::write_value(&mut io::stdout().lock(), &view)
                    .context("failed to write mod enable/disable JSON output")?;
                return Ok(CommandOutcome::Exited(1));
            }
            write_impacts_stderr(
                &impacts,
                &format!("Dependency impacts detected before {action}:"),
                output::stderr_console_mode(),
                &mut io::stderr().lock(),
            )
            .context("failed to write dependency impacts")?;
            if !output::prompts_enabled() {
                return Err(blocked_error(action, false, &impacts));
            }
            let confirmed = confirm::prompt_yes_no_tty(
                &rich!("Continue and {action} anyway?"),
                "dependency impact confirmation",
            )?;
            if !confirmed {
                let style = OutputStyle::stderr();
                let mut stderr = io::stderr().lock();
                writeln!(
                    stderr,
                    "{}",
                    line(&rich!("[Cancelled; no files were modified.](muted)"), &style)
                )?;
                return Ok(CommandOutcome::Exited(1));
            }

            // Re-invoke with frozen file list and allow_impacts=true; force_overwrite stays strictly
            // tied to explicit -f/--force so confirming an impact warning never enables overwriting.
            let second = executor
                .call::<SetEnabled>(Input {
                    scope,
                    target: LifecycleTarget::Frozen(frozen),
                    enabled,
                    force_overwrite: options.force,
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
                        enabled,
                        outcome: Outcome::Applied,
                        directory: Some(&directory),
                        items: &items,
                        impacts: &[],
                        ignored_impacts: &ignored_impacts,
                        nested_only_matches: &[],
                    };
                    render_console_json(&mut io::stdout().lock(), &view, format)
                        .context("failed to write mod enable/disable output")?;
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
                    anyhow::bail!("unexpected response after confirmed mod {action}")
                }
            }
        }
    }
}
