//! Shared dependency health check options, exit-code contract, and Host execution flow.

use std::{io, num::NonZeroUsize};

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use mcpm_backend::operations::mods::{dep_graph::BuildInput, loading::ScopeInput};
use mcpm_exec::service::Executor;
use mcpm_rich::{Rich, rich};

use crate::{
    commands::CommandOutcome,
    display::dep_graph::check as display_check,
    help::Help,
    terminal,
};

use super::{
    build::build_graph,
    selector::{ExternalSelector, into_external_inputs},
};

#[derive(Args, Debug)]
pub(in crate::commands) struct CheckOptions {
    /// Maximum number of mod files identified concurrently.
    #[arg(short = 'p', long, value_name = "COUNT")]
    parallelism: Option<NonZeroUsize>,
    /// Add an external component as loader:modid[:version]; repeat to add more.
    #[arg(long, value_name = "LOADER:MODID[:VERSION]")]
    external: Vec<ExternalSelector>,
    /// Include disabled .jar.disabled mod files in the dependency check.
    #[arg(long)]
    include_disabled: bool,
    /// Treat mod identification failures as warnings instead of failing the exit code.
    #[arg(long)]
    allow_incomplete: bool,
    /// Include column names in Raw TSV output; ignored in Console.
    #[arg(short = 'H', long)]
    headers: bool,
}

/// Shared CLI help body for `mods check` and `server mods check`.
pub(in crate::commands) fn after_help(scope_note: Rich) -> StyledStr {
    let mut help = Help::new();
    let mut behavior = scope_note;
    behavior.extend(rich!(
        "Checks missing or incompatible required dependencies, declared conflicts and breaks, and duplicate top-level mods sharing the same loader and mod ID. Nested mods and external components do not count as duplicate top-level mods.\n\n\
         Exits with status `0` only when no dependency problems are found and every scanned mod file is identified (or `--allow-incomplete` is passed). Otherwise exits with status `1` and writes a summary to stderr."
    ));
    help.section("Behavior", &behavior).section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): colored problem tree when issues exist, or a pass/incomplete status line.
            - [Raw](primary) (`--raw` or redirected stdout): 7-column TSV (`issue_kind`, `loader`, `modid`, `declared_by`, `relation_kind`, `version_req`, `candidate_state`). Passes produce no prose on stdout; `-H`/`--headers` prints column names.
            "
        ),
    );
    help.finish()
}

/// Runs dependency health analysis on the target scope and returns the command exit outcome.
pub(in crate::commands) async fn run(
    scope: ScopeInput,
    options: CheckOptions,
    executor: &Executor,
) -> Result<CommandOutcome> {
    let graph = build_graph(
        executor,
        BuildInput {
            scope,
            external: into_external_inputs(options.external),
            include_disabled: options.include_disabled,
            parallelism: options.parallelism.map(NonZeroUsize::get),
            view: None,
            include_snapshot: false,
            include_problems: terminal::stdout_is_tty(),
        },
    )
    .await?;

    display_check::write_output(
        &graph,
        options.allow_incomplete,
        options.headers,
        &mut io::stdout().lock(),
    )?;

    let has_issues = !graph.issues.is_empty();
    let incomplete = graph.identification_failures > 0 && !options.allow_incomplete;
    if !has_issues && !incomplete {
        Ok(CommandOutcome::Completed)
    } else {
        display_check::write_failure_summary(
            graph.issues.len(),
            graph.identification_failures,
            options.allow_incomplete,
            &mut io::stderr().lock(),
        )?;
        Ok(CommandOutcome::Exited(1))
    }
}
