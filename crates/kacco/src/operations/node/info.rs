//! Velocity node metadata, `node.toml`, and read-only `velocity.toml` inspection on the owning Host.

use std::path::PathBuf;

use anyhow::Result;
use kacco_exec::operation::Operation;
use kacco_lib::local::node::{
    NodeIdentity, NodeWorkspace,
    config::{self as node_config, ConfigurationFiles},
    velocity_toml::{self, VelocityTomlStatus},
};
use serde::{Deserialize, Serialize};

pub use crate::operations::info::StartCommand;

/// Host inspection operation restricted strictly to Velocity Node workspaces (`node.info`).
pub struct Info;

impl Operation for Info {
    const ID: &'static str = "node.info";
    type Input = InfoInput;
    type Output = NodeInfo;

    async fn run(input: InfoInput) -> Result<NodeInfo> {
        let backend_config = crate::config::current();
        tokio::task::spawn_blocking(move || inspect_node_info(input, &backend_config)).await?
    }
}

/// Request payload for `node.info`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InfoInput {
    pub path: PathBuf,
    #[serde(default)]
    pub full_command: bool,
}

/// Transport-safe Velocity node workspace inspection snapshot.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeInfo {
    pub name: String,
    pub path: String,
    pub metadata_version: u32,
    pub identity: NodeIdentity,
    pub configuration: ConfigurationFiles,
    pub velocity_toml: VelocityTomlStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<StartCommand>,
}

impl NodeInfo {
    /// Builds a complete snapshot for an already-loaded [`NodeWorkspace`].
    pub fn from_node(
        node: &NodeWorkspace,
        full_command: bool,
        backend_config: &crate::config::BackendConfig,
    ) -> Result<Self> {
        let configuration = node_config::configuration_files(node.path())?;
        let working_dir = node_config::read_working_directory(node.path())
            .ok()
            .flatten();
        let velocity_toml = velocity_toml::read_summary(node.path(), working_dir.as_deref());
        let start = if full_command {
            node_config::describe_with_java(node.path(), &backend_config.server.java)?
                .map(StartCommand::from)
        } else {
            None
        };
        Ok(Self {
            name: node.name().to_owned(),
            path: node.path().display().to_string(),
            metadata_version: node.metadata_version(),
            identity: node.metadata().node.clone(),
            configuration,
            velocity_toml,
            start,
        })
    }
}

/// Shared Host inspection entry point used by both `node.info` and unified `info`.
pub(crate) fn inspect_node_info(
    input: InfoInput,
    backend_config: &crate::config::BackendConfig,
) -> Result<NodeInfo> {
    let node = crate::workspace::inspect_node(input.path)?;
    NodeInfo::from_node(&node, input.full_command, backend_config)
}
