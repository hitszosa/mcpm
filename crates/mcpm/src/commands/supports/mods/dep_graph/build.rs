//! Dependency graph construction, TTY export guard, and Host build streaming.

use std::{
    fs::File,
    io::{self, BufWriter, Write},
    num::NonZeroUsize,
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use kacco::operations::mods::{
    dep_graph::{Build, BuildEvent, BuildInput, BuildOutput, write_export},
    loading::ScopeInput,
};
use kacco_exec::{error::TippedError, service::Executor};
use kacco_rich::{Rich, rich};
use thiserror::Error;

use crate::{
    help::Help,
    output::{
        self, ConsoleMode, OutputFormat,
        shared::mods::dep_graph::build::{self as build_output},
    },
    progress::Progress,
};

use super::selector::{ExternalSelector, into_external_inputs};

#[derive(Args, Debug)]
pub(in crate::commands) struct BuildOptions {
    /// Write graph JSON to this local file instead of stdout; overwrites an existing file.
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,
    /// Add an external component as loader:modid[:version]; repeat to add more.
    #[arg(long, value_name = "LOADER:MODID[:VERSION]")]
    external: Vec<ExternalSelector>,
    /// Maximum number of mod files identified concurrently.
    #[arg(short = 'p', long, value_name = "COUNT")]
    parallelism: Option<NonZeroUsize>,
    /// Include disabled .jar.disabled mod files when building the graph.
    #[arg(long)]
    include_disabled: bool,
}

/// Resolves and validates the active output format for `mods dep-graph build` before contacting any Host.
pub(in crate::commands) fn resolve_format() -> Result<OutputFormat> {
    Ok(output::resolve("mods dep-graph build", build_output::MODE)?)
}

impl BuildOptions {
    /// Rejects dumping raw graph JSON directly to an interactive terminal before contacting the Host.
    pub(in crate::commands) fn ensure_export_target(&self, format: OutputFormat) -> Result<()> {
        validate_export_target(self.output.is_some(), format, output::console_mode())
    }

    pub(in crate::commands) async fn run(
        self,
        scope: ScopeInput,
        executor: &Executor,
        format: OutputFormat,
    ) -> Result<()> {
        self.ensure_export_target(format)?;
        let graph = build_graph(
            executor,
            BuildInput {
                scope,
                external: into_external_inputs(self.external),
                include_disabled: self.include_disabled,
                parallelism: self.parallelism.map(NonZeroUsize::get),
                view: None,
                include_snapshot: true,
                include_problems: false,
            },
            format,
        )
        .await?;
        if let Some(path) = self.output {
            let file = File::create(&path)
                .with_context(|| format!("failed to create dependency graph output {path:?}"))?;
            let mut output = BufWriter::new(file);
            write_export(&graph.snapshot, &mut output)
                .with_context(|| format!("failed to write dependency graph to {path:?}"))?;
            output
                .flush()
                .with_context(|| format!("failed to flush dependency graph output {path:?}"))?;

            let mut stdout = io::stdout().lock();
            let receipt = build_output::Output {
                path: &path,
                bytes: graph.snapshot.len(),
                identification_failures: graph.identification_failures,
            };
            output::render_console_json(&mut stdout, &receipt, format)
                .context("failed to write dependency graph build summary")?;
            stdout
                .flush()
                .context("failed to flush dependency graph build summary")?;
        } else {
            let mut stdout = io::stdout().lock();
            build_output::write_snapshot(&graph.snapshot, &mut stdout)
                .context("failed to write dependency graph to stdout")?;
            stdout
                .flush()
                .context("failed to flush dependency graph stdout")?;
        }
        Ok(())
    }
}

pub(in crate::commands) fn after_help(scope_note: Rich) -> StyledStr {
    let mut help = Help::new();
    help.section("Behavior", &scope_note).section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default): on an interactive terminal, requires `-o`/`--output <FILE>` and prints a confirmation summary (refuses to dump raw JSON to a TTY). When stdout is piped or redirected, writes the versioned graph JSON snapshot directly to stdout if `-o` is omitted, or prints a plain summary if `-o` is given.
            - [JSON](primary) (`--json`): writes the versioned graph JSON snapshot directly to stdout when `-o` is omitted (even on a terminal), or writes a JSON receipt object (`output`, `bytes`, `identification_failures`) when `-o` is given; keeps stderr silent for per-file identification failures.
            "
        ),
    );
    help.finish()
}

/// Validates whether exporting raw graph JSON to the chosen target is safe for the resolved mode.
pub(crate) fn validate_export_target(
    has_output_file: bool,
    format: OutputFormat,
    console_mode: ConsoleMode,
) -> Result<()> {
    if !has_output_file
        && format == OutputFormat::Console
        && console_mode == ConsoleMode::Interactive
    {
        return Err(TippedError::new(
            anyhow::Error::new(InteractiveStdoutBlocked),
            Some(rich!(
                "Pass `-o <FILE>` to write a file, pipe or redirect stdout, or pass `--json` to print JSON to the terminal."
            )),
            None,
        )
        .into());
    }
    Ok(())
}

pub(in crate::commands) async fn build_graph(
    executor: &Executor,
    input: BuildInput,
    format: OutputFormat,
) -> Result<BuildOutput> {
    let mut stream = executor.call::<Build>(input).await?;
    let progress = Progress::new("Scanning mod directory...", "Identifying mods");
    let mut result = None;
    while let Some(event) = stream.next().await {
        match event? {
            BuildEvent::Progress { completed, total } => {
                if completed == 0 {
                    progress.set_total(total);
                }
                progress.set_position(completed);
            }
            BuildEvent::Diagnostic(error) => {
                let err = error.into_inner();
                if format == OutputFormat::Json {
                    crate::logging::record_error(&err);
                } else {
                    progress.report(&err);
                }
            }
            BuildEvent::Finished(output) => result = Some(output),
        }
    }
    result.context("dependency graph build ended without a result")
}

#[derive(Debug, Error)]
#[error("refusing to write dependency graph JSON directly to an interactive terminal")]
struct InteractiveStdoutBlocked;

#[cfg(test)]
mod tests {
    use super::validate_export_target;
    use crate::output::{ConsoleMode, OutputFormat};

    #[test]
    fn export_target_guard_only_blocks_interactive_console_without_output_file() {
        for (has_file, format, mode, expected_ok) in [
            (false, OutputFormat::Console, ConsoleMode::Interactive, false),
            (false, OutputFormat::Console, ConsoleMode::Plain, true),
            (false, OutputFormat::Json, ConsoleMode::Interactive, true),
            (false, OutputFormat::Json, ConsoleMode::Plain, true),
            (true, OutputFormat::Console, ConsoleMode::Interactive, true),
            (true, OutputFormat::Console, ConsoleMode::Plain, true),
            (true, OutputFormat::Json, ConsoleMode::Interactive, true),
            (true, OutputFormat::Json, ConsoleMode::Plain, true),
        ] {
            assert_eq!(
                validate_export_target(has_file, format, mode).is_ok(),
                expected_ok,
                "case has_file={has_file} format={format:?} mode={mode:?}"
            );
        }
    }
}
