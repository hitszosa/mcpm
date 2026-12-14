//! Live and offline dependency tree viewing over Host graph builds or saved JSON snapshots.

mod filter;

use std::{
    future::Future,
    io::{self, IsTerminal, Read, Write},
    num::NonZeroUsize,
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use kacco::operations::mods::{
    dep_graph::{
        BuildInput, GraphInput, Identifier, Inspect, InspectAction, InspectInput, InspectOutput,
        ViewInput,
    },
    loading::ScopeInput,
};
use kacco_exec::service::{Executor, Target};
use kacco_rich::{Rich, rich};
use thiserror::Error;

use crate::{
    help::Help,
    output::{self, OutputFormat, shared::mods::dep_graph::view as view_output},
};

use super::{
    build::build_graph,
    selector::{ExternalSelector, ModSelector, into_external_inputs},
};

/// Shared tree-projection and filtering arguments for both live and offline `dep-graph view`.
#[derive(Args, Debug)]
pub(in crate::commands) struct ViewQueryArgs {
    /// Root mods as loader:modid; defaults to all mods with candidates, sorted by loader and ID.
    #[arg(value_name = "LOADER:MODID", num_args = 0..)]
    targets: Vec<ModSelector>,
    /// Show mods declaring relations to the target, following incoming edges.
    #[arg(short = 'R', long, help_heading = "Filter options")]
    reverse: bool,
    /// Hide roots with no displayed children, except selected duplicate top-level mods.
    #[arg(short = 'S', long, visible_alias = "iir", help_heading = "Filter options")]
    ignore_isolated_root: bool,
    #[command(flatten, next_help_heading = "Filter options")]
    filter: filter::FilterArgs,
}

impl ViewQueryArgs {
    pub(super) fn into_input(self) -> ViewInput {
        ViewInput {
            targets: self
                .targets
                .into_iter()
                .map(|target| Identifier::from(&target.0))
                .collect(),
            reverse: self.reverse,
            ignore_isolated_root: self.ignore_isolated_root,
            filter: self.filter.into_input(),
        }
    }
}

/// Shared live-build options for `dep-graph view`.
/// Note: `--parallelism` intentionally omits `-p` because `FilterArgs` binds `-p` to `--problem`.
#[derive(Args, Default, Debug)]
pub(in crate::commands) struct LiveViewBuildArgs {
    /// Include disabled .jar.disabled mod files when building a live view.
    #[arg(long, help_heading = "Live build options")]
    include_disabled: bool,
    /// Add an external component as loader:modid[:version]; repeat to add more.
    #[arg(long, value_name = "LOADER:MODID[:VERSION]", help_heading = "Live build options")]
    external: Vec<ExternalSelector>,
    /// Maximum number of mod files identified concurrently during a live view.
    #[arg(long, value_name = "COUNT", help_heading = "Live build options")]
    parallelism: Option<NonZeroUsize>,
}

impl LiveViewBuildArgs {
    pub(in crate::commands) fn has_explicit_args(&self) -> bool {
        self.include_disabled || !self.external.is_empty() || self.parallelism.is_some()
    }
}

/// Resolves and validates the active output format for `mods dep-graph view` before contacting any Host.
pub(in crate::commands) fn resolve_format() -> Result<OutputFormat> {
    Ok(output::resolve("mods dep-graph view", view_output::MODE)?)
}

pub(in crate::commands) fn after_help(scope_note: Rich) -> StyledStr {
    let mut help = Help::new();
    let mut behavior = scope_note;
    behavior.extend(rich!(
        "By default, shows `required`, `breaks`, and `conflicts` relations while ignoring `minecraft`. Pass `-p`/`--problem` to inspect dependency problems and duplicate top-level mods; pass `--parallelism` (long option only) to tune live identification concurrency."
    ));
    help.section("Behavior", &behavior)
        .section(
            "Input Modes",
            &rich!(
                "
                - [Live mode](primary) (default): builds and filters the dependency tree directly from the target without exporting JSON.
                - [Offline mode](primary): reads a saved dependency graph JSON when `-i`/`--from-file` (alias `--input`) is passed, or when no live options are given and non-empty JSON is piped on stdin.
                "
            ),
        )
        .section(
            "Modes",
            &rich!(
                "
                - [Console](primary) (default): indented dependency trees with status and version colors on terminals, or plain text with explicit `[matched]`/`[unmatched]`/`[unknown]` markers when piped or redirected.
                - [JSON](primary) (`--json`): JSON object with `reverse`, `identification_failures`, and recursive `children` trees.
                "
            ),
        );
    help.finish()
}

pub(in crate::commands) async fn run<F>(
    from_file: Option<PathBuf>,
    has_explicit_live_args: bool,
    ssh_requested: bool,
    build: LiveViewBuildArgs,
    query: ViewQueryArgs,
    format: OutputFormat,
    resolve_live: impl FnOnce() -> F,
) -> Result<()>
where
    F: Future<Output = Result<(Executor, ScopeInput)>>,
{
    let view_input = query.into_input();
    let stdin = io::stdin();
    let is_terminal = stdin.is_terminal();
    let source = resolve_view_source(
        from_file,
        has_explicit_live_args,
        ssh_requested,
        stdin.lock(),
        is_terminal,
    )?;
    let view = match source {
        ViewSource::Offline(graph) => run_offline(graph, view_input).await?,
        ViewSource::Live => {
            let (executor, scope) = resolve_live().await?;
            run_live(scope, build, view_input, format, &executor).await?
        }
    };
    let mut stdout = io::stdout().lock();
    output::render_console_json(&mut stdout, &view_output::Output { view: &view }, format)
        .context("failed to write dependency graph view")?;
    stdout
        .flush()
        .context("failed to flush dependency graph view")
}

async fn run_offline(
    graph: GraphInput,
    view_input: ViewInput,
) -> Result<kacco::operations::mods::dep_graph::ViewOutput> {
    let executor = Executor::open(Target::Local).await?;
    let InspectOutput::View(view) = executor
        .call::<Inspect>(InspectInput {
            graph,
            action: InspectAction::View(view_input),
        })
        .await?
    else {
        anyhow::bail!("unexpected dependency graph inspection result");
    };
    Ok(view)
}

async fn run_live(
    scope: ScopeInput,
    build: LiveViewBuildArgs,
    view_input: ViewInput,
    format: OutputFormat,
    executor: &Executor,
) -> Result<kacco::operations::mods::dep_graph::ViewOutput> {
    let output = build_graph(
        executor,
        BuildInput {
            scope,
            external: into_external_inputs(build.external),
            include_disabled: build.include_disabled,
            parallelism: build.parallelism.map(NonZeroUsize::get),
            view: Some(view_input),
            include_snapshot: false,
            include_problems: false,
        },
        format,
    )
    .await?;
    output
        .view
        .context("dependency graph build did not return requested view")
}

#[derive(Debug)]
pub(crate) enum ViewSource {
    Offline(GraphInput),
    Live,
}

/// Decides between offline snapshot inspection and live graph construction.
pub(crate) fn resolve_view_source(
    from_file: Option<PathBuf>,
    has_explicit_live_args: bool,
    ssh_requested: bool,
    mut stdin: impl Read,
    stdin_is_terminal: bool,
) -> Result<ViewSource> {
    if let Some(path) = from_file {
        if ssh_requested {
            return Err(OfflineWithSsh.into());
        }
        if path.as_os_str() == "-" {
            if stdin_is_terminal {
                return Err(MissingInput.into());
            }
            let mut bytes = Vec::new();
            stdin
                .read_to_end(&mut bytes)
                .context("failed to read dependency graph from stdin")?;
            if bytes.iter().all(u8::is_ascii_whitespace) {
                return Err(EmptyInput.into());
            }
            return Ok(ViewSource::Offline(GraphInput::Bytes(bytes)));
        }
        return Ok(ViewSource::Offline(GraphInput::File(path)));
    }
    if !has_explicit_live_args && !ssh_requested && !stdin_is_terminal {
        let mut bytes = Vec::new();
        stdin
            .read_to_end(&mut bytes)
            .context("failed to read dependency graph from stdin")?;
        if !bytes.iter().all(u8::is_ascii_whitespace) {
            return Ok(ViewSource::Offline(GraphInput::Bytes(bytes)));
        }
    }
    Ok(ViewSource::Live)
}

#[derive(Debug, Error)]
#[error("--from-file runs locally and cannot be combined with --ssh")]
struct OfflineWithSsh;

#[derive(Debug, Error)]
#[error("no graph input: specify -i FILE or pipe graph JSON on stdin")]
struct MissingInput;

#[derive(Debug, Error)]
#[error("stdin did not contain dependency graph JSON")]
struct EmptyInput;

#[cfg(test)]
mod tests {
    use super::{ViewSource, resolve_view_source};
    use kacco::operations::mods::dep_graph::GraphInput;
    use std::path::PathBuf;

    #[test]
    fn resolves_offline_pipe_live_default_ssh_rejection_and_explicit_live_override() {
        assert!(matches!(
            resolve_view_source(Some(PathBuf::from("g.json")), false, false, &b""[..], true)
                .unwrap(),
            ViewSource::Offline(GraphInput::File(path)) if path == PathBuf::from("g.json")
        ));
        assert!(matches!(
            resolve_view_source(Some(PathBuf::from("-")), false, false, &b"{}"[..], false)
                .unwrap(),
            ViewSource::Offline(GraphInput::Bytes(bytes)) if bytes == b"{}"
        ));
        assert!(
            resolve_view_source(Some(PathBuf::from("g.json")), false, true, &b""[..], true)
                .is_err()
        );
        assert!(
            resolve_view_source(Some(PathBuf::from("-")), false, true, &b"{}"[..], false).is_err()
        );
        assert!(
            resolve_view_source(Some(PathBuf::from("-")), false, false, &b""[..], true).is_err()
        );
        assert!(
            resolve_view_source(Some(PathBuf::from("-")), false, false, &b" \n"[..], false)
                .is_err()
        );
        // Piped non-empty stdin without explicit live flags or --ssh uses offline mode.
        assert!(matches!(
            resolve_view_source(None, false, false, &b"{}"[..], false).unwrap(),
            ViewSource::Offline(GraphInput::Bytes(bytes)) if bytes == b"{}"
        ));
        // Empty redirected stdin (e.g. /dev/null in scripts) falls through to live mode.
        assert!(matches!(
            resolve_view_source(None, false, false, &b""[..], false).unwrap(),
            ViewSource::Live
        ));
        // Terminal stdin uses live mode.
        assert!(matches!(
            resolve_view_source(None, false, false, &b""[..], true).unwrap(),
            ViewSource::Live
        ));
        // Explicit live flags or --ssh stay in live mode even when stdin is redirected.
        assert!(matches!(
            resolve_view_source(None, true, false, &b"{}"[..], false).unwrap(),
            ViewSource::Live
        ));
        assert!(matches!(
            resolve_view_source(None, false, true, &b"{}"[..], false).unwrap(),
            ViewSource::Live
        ));
    }
}
