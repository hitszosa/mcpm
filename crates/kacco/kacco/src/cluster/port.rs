//! Deterministic port resolution, child runtime status gating, and OS TCP port availability
//! snapshots for Velocity cluster orchestration.
//!
//! Enforces strict port truth: running children contribute only their shim's `planned_port`,
//! offline children contribute only static CLI/config-file ports, and `auto` port selection
//! deducts ports in memory against an OS listener snapshot without creating host port locks.

use std::{
    collections::HashSet,
    num::NonZeroU16,
    path::Path,
};

use anyhow::{Context, Result, bail};
use kacco_lib::local::{
    managed::process::{
        ArgumentPort, ConfiguredPort, PortSet, network::TcpListeners, velocity_argument_port,
    },
    mc::server::config as server_config,
    node::{config::{self as node_config, NodeConfig}, velocity_toml},
};

use crate::{
    operations::shim::{
        FullStatusOutput, FullStatusSnapshot, LaunchOrigin, LiveEndpoints, NetworkStatus, State,
    },
    workspace::HostDomain,
};

/// Accepted runtime states for a direct managed child during cluster launch or reload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChildRuntimeGate {
    /// Child is stably `State::Running` with a deterministic shim `planned_port`.
    Running {
        port: NonZeroU16,
        run_id: String,
        origin: LaunchOrigin,
    },
    /// Child has no active managed run (`NoManagedRun` or `State::Exited`).
    Stopped,
}

/// Evaluates whether `status` passes the strict cluster child gate.
///
/// Only steady `Running` with a deterministic `planned_port` and fully stopped workspaces
/// (`NoManagedRun` / `State::Exited`) are accepted; transitional states (`Restarting`,
/// `Stopping`, `Killing`) or `Running` without a `planned_port` are rejected explicitly.
pub(crate) fn evaluate_child_gate(status: FullStatusOutput) -> Result<ChildRuntimeGate> {
    match status {
        FullStatusOutput::NoManagedRun { .. } => Ok(ChildRuntimeGate::Stopped),
        FullStatusOutput::Managed(full) => match &full.snapshot.state {
            State::Exited { .. } => Ok(ChildRuntimeGate::Stopped),
            State::Running { .. } => {
                let Some(port) = extract_planned_port(&full) else {
                    bail!(
                        "child workspace is running without a deterministic planned port; refusing to guess from live sockets"
                    );
                };
                Ok(ChildRuntimeGate::Running {
                    port,
                    run_id: full.snapshot.reference.run_id,
                    origin: full.snapshot.origin,
                })
            }
            State::Restarting { .. } => {
                bail!("child workspace is currently restarting; refusing cluster attach or launch")
            }
            State::Stopping { .. } => {
                bail!("child workspace is currently stopping; refusing cluster attach or launch")
            }
            State::Killing => {
                bail!("child workspace is currently being killed; refusing cluster attach or launch")
            }
        },
    }
}

/// Extracts the deterministic `planned_port` reported by a live shim snapshot, if any.
pub(crate) fn extract_planned_port(full: &FullStatusSnapshot) -> Option<NonZeroU16> {
    let endpoints = &full.live.as_ref()?.process.as_ref()?.endpoints;
    match endpoints {
        LiveEndpoints::Server { game_port, .. } => game_port.map(|planned| planned.port),
        LiveEndpoints::Node { proxy_port, .. } => proxy_port.map(|planned| planned.port),
    }
}

/// Extracts whether the running child's Java process is observed listening on its planned port.
pub(crate) fn extract_listening(full: &FullStatusSnapshot) -> Option<bool> {
    let endpoints = &full.live.as_ref()?.process.as_ref()?.endpoints;
    match endpoints {
        LiveEndpoints::Server {
            game_port: Some(_),
            network: NetworkStatus::Observed { endpoints, .. },
            ..
        } => Some(!endpoints.game_listen.is_empty()),
        LiveEndpoints::Node {
            proxy_port: Some(_),
            network: NetworkStatus::Observed { endpoints, .. },
            ..
        } => Some(!endpoints.proxy_listen.is_empty()),
        _ => None,
    }
}

/// Resolves a Velocity node's own deterministic listening port from its effective `NodeConfig`
/// and resolved `working_dir` without guessing defaults.
pub(crate) fn resolve_node_self_port(
    config: &NodeConfig,
    working_dir: &Path,
) -> Result<ConfiguredPort> {
    match velocity_argument_port(config.proxy.port, &config.proxy.extra_arguments) {
        ArgumentPort::Specified(port) => Ok(ConfiguredPort::Port(port)),
        ArgumentPort::Unknown => Ok(ConfiguredPort::Unknown),
        ArgumentPort::NotSpecified => velocity_toml::read_configured_bind_port(working_dir),
    }
}

/// Reads an offline managed child's statically configured port (`port = "inherit"`), rejecting
/// missing or ambiguous port configurations without guessing defaults.
pub(crate) fn read_static_configured_port(root: &Path, domain: HostDomain) -> Result<NonZeroU16> {
    let configured = match domain {
        HostDomain::Server => server_config::read_configured_port(root)?,
        HostDomain::Node => node_config::read_configured_port(root)?,
    };
    match configured {
        ConfiguredPort::Port(port) => Ok(port),
        ConfiguredPort::Missing => bail!(
            "cannot resolve port = \"inherit\" for {}: no listening port is configured in launch options or runtime config file",
            root.display()
        ),
        ConfiguredPort::Unknown => bail!(
            "cannot resolve port = \"inherit\" for {}: configured listening port is ambiguous or invalid",
            root.display()
        ),
    }
}

/// Point-in-time snapshot of all TCP ports currently listening on the Host OS.
#[derive(Debug, Clone)]
pub(crate) struct OsPorts {
    ports: HashSet<u16>,
}

impl OsPorts {
    /// Enumerates every local TCP listener currently in `LISTEN` state.
    pub(crate) fn snapshot() -> Result<Self> {
        let listeners =
            TcpListeners::read().context("failed to inspect listening TCP ports on host")?;
        Ok(Self {
            ports: listeners.listening_ports(),
        })
    }

    /// Picks the lowest port in `range` that is neither already reserved in `used_ports` nor
    /// currently listening on the Host OS.
    pub(crate) fn pick_auto(
        &self,
        range: &PortSet,
        used_ports: &HashSet<u16>,
    ) -> Result<NonZeroU16> {
        range
            .iter()
            .find(|port| !used_ports.contains(&port.get()) && !self.ports.contains(&port.get()))
            .with_context(|| {
                format!(
                    "no free port available in configured portRange ({range}); all ports are occupied or already allocated"
                )
            })
    }

    /// Verifies that an explicit (`Fixed` or `Inherit`) port is neither already allocated in this
    /// cluster orchestration nor currently listening on the Host OS.
    pub(crate) fn ensure_available(
        &self,
        port: NonZeroU16,
        used_ports: &HashSet<u16>,
        route: &str,
    ) -> Result<()> {
        if used_ports.contains(&port.get()) {
            bail!(
                "port {port} for route {route:?} is already allocated by another node or server in this cluster launch"
            );
        }
        if self.ports.contains(&port.get()) {
            bail!("port {port} for route {route:?} is already listening on this host");
        }
        Ok(())
    }
}
