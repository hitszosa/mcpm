//! Host operation and syntax helper for resolving `@route[/subroute...]` cluster child selectors.

use std::path::PathBuf;

use anyhow::Result;
use kacco_exec::operation::Operation;
use serde::{Deserialize, Serialize};

pub use crate::cluster::{
    ClusterChildRef, ClusterSelector, ResolvedClusterChild, parse_child_selector,
    parse_route_segments,
};

/// Read-only Host operation resolving a `@route[/subroute...]` cluster selector from `root`.
pub struct ResolveChild;

impl Operation for ResolveChild {
    const ID: &'static str = "cluster.resolve_child";
    type Input = ResolveChildInput;
    type Output = ResolvedClusterChild;

    async fn run(input: Self::Input) -> Result<Self::Output> {
        crate::cluster::resolve::resolve_child(input.root, input.raw, input.segments).await
    }
}

/// Request payload for `cluster.resolve_child`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolveChildInput {
    pub root: PathBuf,
    pub raw: String,
    pub segments: Vec<String>,
}
