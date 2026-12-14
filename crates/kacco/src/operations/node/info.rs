//! Velocity node metadata, `node.toml`, and read-only `velocity.toml` inspection on the owning Host.

use std::{fs, path::PathBuf};

use anyhow::Result;
use kacco_exec::operation::Operation;
use kacco_lib::local::node::{
    NodeIdentity, NodeWorkspace,
    config::{
        self as node_config, ClusterConfig, ClusterPortPolicy, ClusterServerEntry,
        ConfigurationFiles, OnStopPolicy, PortSet,
    },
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
    pub cluster: Option<NodeClusterSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<StartCommand>,
}

/// Static `[cluster]` summary extracted from `node.toml` for `node.info` (never probes processes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeClusterSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port_range: Option<PortSet>,
    pub auto_start: bool,
    #[serde(default)]
    pub override_auth: bool,
    pub on_stop: OnStopPolicy,
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub try_order: Option<Vec<String>>,
    #[serde(default)]
    pub servers: Vec<NodeClusterServerSummary>,
}

impl NodeClusterSummary {
    fn from_config(cluster: &ClusterConfig) -> Self {
        let servers = cluster
            .servers
            .iter()
            .map(|(route, entry)| NodeClusterServerSummary {
                route: route.clone(),
                target: match entry {
                    ClusterServerEntry::Managed(server) => NodeClusterServerTarget::Managed {
                        path: server.path.clone(),
                        port: server.port,
                        auto_start: cluster.effective_auto_start(server),
                        override_auth: cluster.effective_override_auth(server),
                        on_stop: cluster.effective_on_stop(server),
                        host: cluster.effective_host(server).to_owned(),
                        port_range: cluster.effective_port_range(server).cloned(),
                    },
                    ClusterServerEntry::External(server) => NodeClusterServerTarget::External {
                        address: server.address.clone(),
                    },
                },
            })
            .collect();
        Self {
            port_range: cluster.port_range.clone(),
            auto_start: cluster.default_auto_start(),
            override_auth: cluster.default_override_auth(),
            on_stop: cluster.default_on_stop(),
            host: cluster.default_host().to_owned(),
            try_order: cluster.try_order.clone(),
            servers,
        }
    }
}

/// One statically declared backend entry in `[cluster.servers]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeClusterServerSummary {
    pub route: String,
    pub target: NodeClusterServerTarget,
}

/// Managed vs external declaration details for [`NodeClusterServerSummary`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NodeClusterServerTarget {
    Managed {
        path: String,
        port: ClusterPortPolicy,
        auto_start: bool,
        #[serde(default)]
        override_auth: bool,
        on_stop: OnStopPolicy,
        host: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port_range: Option<PortSet>,
    },
    External {
        address: String,
    },
}

impl NodeInfo {
    /// Builds a complete snapshot for an already-loaded [`NodeWorkspace`].
    pub fn from_node(
        node: &NodeWorkspace,
        full_command: bool,
        backend_config: &crate::config::BackendConfig,
    ) -> Result<Self> {
        let configuration = node_config::configuration_files(node.path())?;
        let parsed_node_config = if configuration.node_toml {
            fs::read_to_string(node.path().join("node.toml"))
                .ok()
                .and_then(|text| node_config::decode_node(&text).ok())
        } else {
            None
        };
        let working_dir = parsed_node_config
            .as_ref()
            .and_then(|config| config.process.working_directory.as_deref());
        let velocity_toml = velocity_toml::read_summary(node.path(), working_dir);
        let cluster = parsed_node_config
            .as_ref()
            .and_then(|config| config.cluster.as_ref())
            .map(NodeClusterSummary::from_config);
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
            cluster,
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
