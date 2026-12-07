//! Shared static and dynamic managed-workspace status execution flows.
//!
//! Handles single-shot Console/Raw status for Minecraft Server and Velocity Node workspaces,
//! as well as Velocity-only dynamic status monitoring (`--dynamic`) for `mcpm [node] status -d`.

use std::{
    io::{self, IsTerminal, Write},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use kacco::{operations::status::StatusQueryOutput, workspace::HostDomain};

use super::{attach, shim_support};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    display::node::dynamic_status::{self, DynamicExitAction, DynamicStatusContext},
    server::RemoteInfo,
    ssh::SshArgs,
    terminal,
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
    pub(crate) no_ui: bool,
    pub(crate) headers: bool,
    pub(crate) input_height: u16,
}

/// Runs Host-routed static or dynamic status for `mcpm [node] status`.
pub(crate) fn run(request: StatusRequest, ssh: SshArgs) -> Result<CommandOutcome> {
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
            write_static(&status, remote.as_ref(), request.headers)?;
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

        let ctx = DynamicStatusContext {
            remote: remote.as_ref(),
            interval: request.interval.unwrap_or(DEFAULT_DYNAMIC_INTERVAL),
            headers: request.headers,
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

        if !terminal::stdout_is_tty() {
            dynamic_status::run_raw(initial, &ctx, fetch).await?;
            return Ok(CommandOutcome::Completed);
        }

        let interactive_tui = !request.no_ui
            && io::stdin().is_terminal()
            && terminal::stderr_is_tty()
            && !console::is_dumb();
        if !interactive_tui {
            dynamic_status::run_console(initial, &ctx, fetch).await?;
            return Ok(CommandOutcome::Completed);
        }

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
                    false,
                    request.input_height,
                )
                .await
            }
        }
    })
}

fn ensure_velocity_domain(status: &StatusQueryOutput) -> Result<()> {
    if let StatusQueryOutput::Single(single) = status
        && single.domain() == HostDomain::Server
    {
        bail!("--dynamic is only supported for Velocity Node workspaces, not Minecraft Server workspaces");
    }
    Ok(())
}

fn write_static(
    status: &StatusQueryOutput,
    remote: Option<&RemoteInfo>,
    headers: bool,
) -> Result<()> {
    let mut stdout = io::stdout().lock();
    match status {
        StatusQueryOutput::Single(single) => match single.domain() {
            HostDomain::Server => {
                crate::display::server::status::write(&mut stdout, single, remote, headers)
                    .context("failed to write server status")?;
            }
            HostDomain::Node => {
                crate::display::node::status::write(&mut stdout, single, remote, headers)
                    .context("failed to write node status")?;
            }
        },
        StatusQueryOutput::Cluster(cluster) => {
            crate::display::node::graph::write(&mut stdout, cluster, remote, headers)
                .context("failed to write cluster status")?;
        }
    }
    stdout.flush().context("failed to flush status")?;
    Ok(())
}
