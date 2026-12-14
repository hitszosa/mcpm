//! Shared dependency health check options, exit-code contract, and Host execution flow.

use std::{
    io::{self, Write},
    num::NonZeroUsize,
};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use kacco::operations::mods::{dep_graph::BuildInput, loading::ScopeInput};
use kacco_exec::service::Executor;
use kacco_rich::{Rich, rich};

use crate::{
    commands::CommandOutcome,
    help::Help,
    output::{
        self, OutputFormat, TsvArgs,
        shared::mods::check::{self as check_output, CheckColumn},
    },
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
    #[command(flatten)]
    tsv: TsvArgs<CheckColumn>,
}

/// Resolves and validates the active output format for `mods check` before contacting any Host.
pub(in crate::commands) fn resolve_format() -> Result<OutputFormat> {
    Ok(output::resolve("mods check", check_output::MODE)?)
}

/// Shared CLI help body for `mods check` and `server mods check`.
pub(in crate::commands) fn after_help(scope_note: Rich) -> StyledStr {
    let mut help = Help::new();
    let mut behavior = scope_note;
    behavior.extend(rich!(
        "Checks missing or incompatible required dependencies, declared conflicts and breaks, and duplicate top-level mods sharing the same loader and mod ID. Nested mods and external components do not count as duplicate top-level mods.\n\n\
         Exits with status `0` only when no dependency problems are found and every scanned mod file is identified (or `--allow-incomplete` is passed). Otherwise writes the complete report to stdout and exits with status `1` (Console and TSV also write a summary to stderr)."
    ));
    help.section("Behavior", &behavior).section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): colored problem tree when issues exist (or plain text with `[matched]`/`[unmatched]`/`[unknown]` markers when piped), or a pass/incomplete status line.
            - [TSV](primary) (`--tsv` or redirected stdout): 7-column TSV (`issue_kind`, `loader`, `modid`, `declared_by`, `relation_kind`, `version_req`, `candidate_state`). Passes produce no data rows; `-H`/`--headers` prints column names and `--columns`/`--column` selects columns.
            - [JSON](primary) (`--json`): JSON object with `passed`, `allow_incomplete`, `identification_failures`, and `issues` (stderr stays silent even on dependency or identification failures).
            "
        ),
    );
    help.finish()
}

/// Runs dependency health analysis on the target scope and returns the command exit outcome.
pub(in crate::commands) async fn run(
    scope: ScopeInput,
    options: CheckOptions,
    format: OutputFormat,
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
            include_problems: format == OutputFormat::Console,
        },
        format,
    )
    .await?;

    let columns = options.tsv.selected(CheckColumn::DEFAULTS);
    let model = check_output::Output {
        graph: &graph,
        allow_incomplete: options.allow_incomplete,
    };
    let mut stdout = io::stdout().lock();
    output::render_table(&mut stdout, &model, format, &columns, options.tsv.headers())
        .context("failed to write dependency check output")?;
    stdout
        .flush()
        .context("failed to flush dependency check output")?;

    let has_issues = !graph.issues.is_empty();
    let incomplete = graph.identification_failures > 0 && !options.allow_incomplete;
    if !has_issues && !incomplete {
        Ok(CommandOutcome::Completed)
    } else {
        if format != OutputFormat::Json {
            check_output::write_failure_summary(
                graph.issues.len(),
                graph.identification_failures,
                options.allow_incomplete,
                &mut io::stderr().lock(),
            )
            .context("failed to write dependency check summary")?;
        }
        Ok(CommandOutcome::Exited(1))
    }
}
