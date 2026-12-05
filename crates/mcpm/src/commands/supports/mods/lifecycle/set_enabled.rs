//! Shared execution flow for `mods enable` and `mods disable`.

use std::{io, num::NonZeroUsize};

use anyhow::Result;
use clap::Args;
use mcpm_backend::operations::mods::{
    lifecycle::{
        LifecycleTarget,
        set_enabled::{Input, Output, SetEnabled},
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

/// Shared flags for `mods enable` and `mods disable`.
#[derive(Args, Debug)]
pub(in crate::commands) struct SetEnabledOptions {
    /// Proceed despite dependency impacts and overwrite existing regular files at the destination path.
    #[arg(short = 'f', long)]
    pub(in crate::commands) force: bool,
    /// Preview planned state changes and dependency impacts without renaming files.
    #[arg(short = 'n', long)]
    pub(in crate::commands) dry_run: bool,
    /// Include column names in Raw TSV output; ignored in Console.
    #[arg(short = 'H', long)]
    pub(in crate::commands) headers: bool,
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
        Output::Applied {
            items,
            ignored_impacts,
            ..
        } => {
            mod_lifecycle::write_ignored_impacts_warning(
                &ignored_impacts,
                &mut io::stderr().lock(),
            )?;
            mod_lifecycle::write_set_enabled_output(
                &items,
                enabled,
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
            mod_lifecycle::write_set_enabled_output(
                &items,
                enabled,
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
            frozen, impacts, ..
        } => {
            mod_lifecycle::write_impacts_stderr(
                &impacts,
                &format!("Dependency impacts detected before {action}:"),
                &mut io::stderr().lock(),
            )?;
            if !(terminal::stdout_is_tty() && terminal::stderr_is_tty()) {
                return Err(mod_lifecycle::blocked_error(action, false, &impacts));
            }
            let confirmed = confirm::prompt_yes_no_tty(
                &rich!("Continue and {action} anyway?"),
                "dependency impact confirmation",
            )?;
            if !confirmed {
                let style = OutputStyle::stderr();
                let mut stderr = io::stderr().lock();
                use std::io::Write as _;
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
                Output::Applied { items, .. } => {
                    mod_lifecycle::write_set_enabled_output(
                        &items,
                        enabled,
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
                    anyhow::bail!("unexpected response after confirmed mod {action}")
                }
            }
        }
    }
}
