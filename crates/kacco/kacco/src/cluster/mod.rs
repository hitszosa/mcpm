//! Single-hop recursive Velocity cluster orchestration, deterministic port resolution,
//! single-layer reload reconciliation, and on-demand read-only topology status collection.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub(crate) mod graph;
pub(crate) mod launch;
pub(crate) mod port;
pub(crate) mod resolve;
pub(crate) mod stop;

pub use graph::{ClusterGraphNode, ClusterStatusGraph, ClusterTargetKind, GraphNodeFlag};
pub use launch::{ReloadOutput, ReloadRouteAction, ReloadRouteOutcome};
pub use resolve::{
    ClusterChildRef, ClusterSelector, ResolvedClusterChild, parse_child_selector,
    parse_route_segments,
};

/// Non-fatal child-level issue recorded during cluster launch or reload.
///
/// Failed children are skipped without rolling back sibling children; fixing the cause
/// and running `node.reload` reconciles the cluster idempotently.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClusterIssue {
    /// Canonical path of the parent Velocity Node that observed this issue.
    pub parent: PathBuf,
    /// Route key declared under `[cluster.servers]` in the parent's `node.toml`.
    pub route: String,
    /// Target workspace path declared for this route (canonical when resolvable).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<PathBuf>,
    /// Detailed error context explaining why this child could not be attached or started.
    pub message: String,
}
