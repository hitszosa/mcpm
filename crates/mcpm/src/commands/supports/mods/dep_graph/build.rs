//! Dependency graph construction, TTY export guard, and Host build streaming.

use std::{
    fs::File,
    io::{self, BufWriter, Write},
    num::NonZeroUsize,
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use mcpm_backend::operations::mods::{
    dep_graph::{Build, BuildEvent, BuildInput, BuildOutput, write_export},
    loading::ScopeInput,
};
use mcpm_exec::{error::TippedError, service::Executor};
use mcpm_rich::{Rich, rich};
use thiserror::Error;

use crate::{help::Help, progress::Progress, terminal};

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

impl BuildOptions {
    /// Rejects dumping raw graph JSON directly to an interactive terminal before contacting the Host.
    pub(in crate::commands) fn ensure_export_target(&self) -> Result<()> {
        validate_export_target(self.output.is_some(), terminal::stdout_is_tty())
    }

    pub(in crate::commands) async fn run(
        self,
        scope: ScopeInput,
        executor: &Executor,
    ) -> Result<()> {
        self.ensure_export_target()?;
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
        } else {
            let mut output = io::stdout().lock();
            write_export(&graph.snapshot, &mut output)
                .context("failed to write dependency graph to stdout")?;
            output
                .flush()
                .context("failed to flush dependency graph stdout")?;
        }
        Ok(())
    }
}

pub(in crate::commands) fn after_help(scope_note: Rich) -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Output",
        &rich!(
            "Writes the dependency graph JSON to `-o <FILE>` when specified, or to stdout when redirected or when `--raw` is passed.\n\n\
             When stdout is an interactive terminal and `-o` is omitted, the command stops before building the graph to avoid flooding the terminal."
        ),
    );
    help.section("Behavior", &scope_note);
    help.finish()
}

/// Validates whether exporting raw graph JSON to the chosen target is safe for the current terminal.
pub(crate) fn validate_export_target(has_output_file: bool, stdout_is_tty: bool) -> Result<()> {
    if !has_output_file && stdout_is_tty {
        return Err(TippedError::new(
            anyhow::Error::new(InteractiveStdoutBlocked),
            Some(rich!(
                "Pass `-o <FILE>` to write a file, pipe or redirect stdout, or pass `--raw` to print JSON to the terminal."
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
            BuildEvent::Diagnostic(error) => progress.report(&error.into_inner()),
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

    #[test]
    fn tty_guard_blocks_only_interactive_stdout_without_output_file() {
        assert!(validate_export_target(false, true).is_err());
        assert!(validate_export_target(true, true).is_ok());
        assert!(validate_export_target(false, false).is_ok());
        assert!(validate_export_target(true, false).is_ok());
    }
}
