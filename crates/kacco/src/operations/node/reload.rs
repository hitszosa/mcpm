//! Host operation for single-layer Velocity Node reload (`node.reload`).
//!
//! Strictly gated to `HostDomain::Node` workspaces (rejects Minecraft Server workspaces with
//! `WorkspaceError::DomainMismatch`). Reconciles direct `[cluster.servers]` children without
//! cascading reloads to child Velocity nodes, synchronizes `velocity.toml` and
//! `.mcpm/run/cluster-state.json`, and sends `velocity reload` when the proxy is running.

use std::path::PathBuf;

use anyhow::{Result, ensure};
use kacco_exec::operation::Operation;
use serde::{Deserialize, Serialize};

pub use crate::cluster::{ClusterIssue, ReloadOutput, ReloadRouteAction, ReloadRouteOutcome};
use crate::workspace::HostDomain;

/// Single-layer Velocity Node reload operation (`node.reload`).
pub struct Reload;

impl Operation for Reload {
    const ID: &'static str = "node.reload";
    type Input = ReloadInput;
    type Output = ReloadOutput;

    async fn run(input: Self::Input) -> Result<Self::Output> {
        ensure!(
            input.expected_domain != Some(HostDomain::Server),
            "node.reload is only supported for Velocity Node workspaces, not Minecraft Server workspaces"
        );
        let backend_config = crate::config::current();
        crate::cluster::launch::reload_node(input.server, input.no_start, &backend_config).await
    }
}

/// Request payload for `node.reload`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReloadInput {
    pub server: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    /// When true, skips starting stopped `[cluster.servers]` children and only reuses running ones.
    #[serde(default)]
    pub no_start: bool,
}
