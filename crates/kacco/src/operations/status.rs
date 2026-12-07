//! Unified Host status query (`status.query`) routing between single-instance status and
//! on-demand read-only Velocity cluster topology collection.
//!
//! Keeps `shim.full_status` strictly single-instance while allowing `mcpm [node] status` to
//! fetch either single-instance status or a complete recursive cluster status graph in one
//! Host round-trip.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use kacco_exec::operation::Operation;
use kacco_lib::local::{
    managed::journal::WorkspaceLock,
    node::config::{self as node_config, NodeOverrides},
};
use serde::{Deserialize, Serialize};

pub use crate::cluster::{
    ClusterGraphNode, ClusterStatusGraph, ClusterTargetKind, GraphNodeFlag,
};
use crate::{
    operations::shim::{FullStatusInput, FullStatusOutput},
    shim,
    workspace::{self, HostDomain},
};

/// Unified Host status query operation (`status.query`).
pub struct Query;

impl Operation for Query {
    const ID: &'static str = "status.query";
    type Input = StatusQueryInput;
    type Output = StatusQueryOutput;

    async fn run(input: Self::Input) -> Result<Self::Output> {
        let server =
            std::fs::canonicalize(&input.server).context("failed to resolve workspace root")?;
        let domain = workspace::resolve_host_domain(&server, input.expected_domain)?;
        workspace::require_current_for_domain(&server, domain)?;

        if domain == HostDomain::Server {
            if input.no_graph {
                bail!(
                    "--no-graph is only supported for Velocity Node workspaces, not Minecraft Server workspaces"
                );
            }
            let status = shim::full_status(FullStatusInput {
                server,
                expected_domain: Some(HostDomain::Server),
            })
            .await?;
            return Ok(StatusQueryOutput::Single(status));
        }

        let root = shim::full_status(FullStatusInput {
            server: server.clone(),
            expected_domain: Some(HostDomain::Node),
        })
        .await?;

        if input.no_graph {
            return Ok(StatusQueryOutput::Single(root));
        }

        let server_read = server.clone();
        let node_config = tokio::task::spawn_blocking(move || -> Result<_> {
            let files = node_config::configuration_files(&server_read)?;
            if !files.node_toml {
                return Ok(None);
            }
            let lock = WorkspaceLock::acquire_read(&server_read)?;
            let snapshot =
                node_config::read_snapshot_locked(&server_read, &lock, &NodeOverrides::default())?;
            Ok(Some(snapshot.config))
        })
        .await
        .context("node configuration read task panicked")??;

        let Some(node_config) = node_config else {
            return Ok(StatusQueryOutput::Single(root));
        };
        let Some(cluster_config) = node_config.cluster.as_ref() else {
            return Ok(StatusQueryOutput::Single(root));
        };

        let graph =
            crate::cluster::graph::collect_cluster_graph(&server, &node_config, cluster_config, &root)
                .await?;
        Ok(StatusQueryOutput::Cluster(ClusterStatusOutput {
            root,
            graph,
        }))
    }
}

/// Request payload for `status.query`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusQueryInput {
    pub server: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    /// When true on a Velocity Node with `[cluster]`, skips topology traversal and returns
    /// single-instance status. Rejected on Minecraft Server workspaces.
    #[serde(default)]
    pub no_graph: bool,
}

/// Unified response returned by `status.query`.
#[expect(
    clippy::large_enum_variant,
    reason = "One status response per query; keep both variants inline to avoid extra indirection"
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "mode", content = "status", rename_all = "snake_case")]
pub enum StatusQueryOutput {
    Single(FullStatusOutput),
    Cluster(ClusterStatusOutput),
}

/// Cluster-mode status pairing the root Velocity Node's full status with its DFS topology graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClusterStatusOutput {
    pub root: FullStatusOutput,
    pub graph: ClusterStatusGraph,
}
