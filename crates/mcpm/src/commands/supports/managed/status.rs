//! Shared static and dynamic managed-workspace status execution flows.
//!
//! Handles single-shot Console/TSV/JSON status for Minecraft Server and Velocity Node workspaces,
//! as well as Velocity-only dynamic status monitoring (`--dynamic`) for `mcpm [node] status -d`.

use std::{
    io::{self, Write},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use kacco::{operations::status::StatusQueryOutput, workspace::HostDomain};

use super::{attach, shim_support};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    output::{
        self, OutputFormat, TsvArgs,
        shared::managed::{
            dynamic_status::{self, DynamicExitAction, DynamicStatusContext},
            status::{self as status_contract, StatusColumn},
        },
    },
    ssh::SshArgs,
};

/// Default polling delay between completed dynamic status snapshots.
pub(crate) const DEFAULT_DYNAMIC_INTERVAL: Duration = Duration::from_secs(1);

/// Minimum allowed `--interval` duration for dynamic status polling.
pub(crate) const MIN_DYNAMIC_INTERVAL: Duration = Duration::from_millis(100);

/// Parses `--interval <DURATION>` for dynamic Velocity status polling (`>= 100ms`).
pub(crate) fn parse_dynamic_interval(value: &str) -> Result<Duration, String> {
    let duration = shim_support::parse_duration(value).map_err(|err| err.to_string())?;
    if duration < MIN_DYNAMIC_INTERVAL {
        return Err("interval must be at least 100ms".to_owned());
    }
    Ok(duration)
}

/// Parameters for single-shot or dynamic status inspection.
pub(crate) struct StatusRequest {
    pub(crate) server: PathBuf,
    pub(crate) expected_domain: Option<HostDomain>,
    pub(crate) no_graph: bool,
    pub(crate) dynamic: bool,
    pub(crate) interval: Option<Duration>,
    pub(crate) tsv: TsvArgs<StatusColumn>,
    pub(crate) input_height: u16,
    pub(crate) format: OutputFormat,
}

/// Runs Host-routed static or dynamic status for `mcpm [node] status`.
pub(crate) fn run(request: StatusRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = request.format;
    let runtime = Runtime::new()?;
    runtime.block_on(async move {
        let (executor, server, remote) = shim_support::connect(ssh, request.server).await?;
        if !request.dynamic {
            let status = shim_support::status_query(
                &executor,
                server,
                request.expected_domain,
                request.no_graph,
            )
            .await?;
            let columns = request.tsv.selected(StatusColumn::defaults_for(&status));
            let out = status_contract::Output {
                status: &status,
                remote: remote.as_ref(),
            };
            let mut stdout = io::stdout().lock();
            output::render_table(&mut stdout, &out, format, &columns, request.tsv.headers())
                .context("failed to write status")?;
            stdout.flush().context("failed to flush status")?;
            return Ok(CommandOutcome::Completed);
        }

        let initial = shim_support::status_query(
            &executor,
            server.clone(),
            request.expected_domain,
            request.no_graph,
        )
        .await?;
        ensure_velocity_domain(&initial)?;

        let columns = request.tsv.selected(StatusColumn::defaults_for(&initial));
        let ctx = DynamicStatusContext {
            remote: remote.as_ref(),
            interval: request.interval.unwrap_or(DEFAULT_DYNAMIC_INTERVAL),
            headers: request.tsv.headers(),
            columns: &columns,
            can_attach: |status| attach::focus::select_next_focus(status, &[]).is_some(),
        };
        let no_graph = request.no_graph;
        let fetch = || {
            let executor = &executor;
            let server = server.clone();
            async move {
                let status =
                    shim_support::status_query(executor, server, Some(HostDomain::Node), no_graph)
                        .await?;
                ensure_velocity_domain(&status)?;
                Ok(status)
            }
        };

        match format {
            OutputFormat::Tsv => {
                dynamic_status::run_tsv(initial, &ctx, fetch).await?;
                Ok(CommandOutcome::Completed)
            }
            OutputFormat::Json => {
                dynamic_status::run_json(initial, &ctx, fetch).await?;
                Ok(CommandOutcome::Completed)
            }
            OutputFormat::Console => {
                dynamic_status::run_console(initial, &ctx, fetch).await?;
                Ok(CommandOutcome::Completed)
            }
            OutputFormat::Tui => {
                match dynamic_status::run_inline_tui(initial, &ctx, fetch).await? {
                    DynamicExitAction::Exit => Ok(CommandOutcome::Completed),
                    DynamicExitAction::Attach(status) => {
                        let history_lines =
                            crossterm::terminal::size().map_or(24, |(_, height)| height as usize);
                        attach::flow_from_cluster_status(
                            executor,
                            server,
                            remote,
                            *status,
                            history_lines,
                            true,
                            request.input_height,
                        )
                        .await
                    }
                }
            }
        }
    })
}

fn ensure_velocity_domain(status: &StatusQueryOutput) -> Result<()> {
    if let StatusQueryOutput::Single(single) = status
        && single.domain() == HostDomain::Server
    {
        bail!(
            "--dynamic is only supported for Velocity Node workspaces, not Minecraft Server workspaces"
        );
    }
    Ok(())
}
