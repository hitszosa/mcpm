//! Unified Host auto-routing `info` operation and shared start-command transport model.

use std::path::PathBuf;

use anyhow::{Result, bail};
use kacco_exec::operation::Operation;
use kacco_lib::local::{mc::server::launch as server_launch, node::config as node_config};
use serde::{Deserialize, Serialize};

use crate::{
    operations::{
        node::info::{self as node_info, NodeInfo},
        server::info::{self as server_info, ServerInfo},
    },
    workspace::HostDomain,
};

/// Unified Host workspace inspection that auto-routes by [`HostDomain`] (or enforces `expected_domain`).
pub struct Info;

impl Operation for Info {
    const ID: &'static str = "info";
    type Input = WorkspaceInfoInput;
    type Output = WorkspaceInfoOutput;

    async fn run(input: WorkspaceInfoInput) -> Result<WorkspaceInfoOutput> {
        let backend_config = crate::config::current();
        tokio::task::spawn_blocking(move || {
            let domain = crate::workspace::resolve_host_domain(&input.path, input.expected_domain)?;
            match domain {
                HostDomain::Server => Ok(WorkspaceInfoOutput::Server(
                    server_info::inspect_server_info(
                        server_info::InfoInput {
                            path: input.path,
                            full_command: input.full_command,
                            allow_legacy: input.allow_legacy,
                        },
                        &backend_config,
                    )?,
                )),
                HostDomain::Node => {
                    if input.upgrade_requested {
                        bail!(
                            "--upgrade is only supported for legacy Minecraft Server workspaces, not Velocity Node workspaces"
                        );
                    }
                    Ok(WorkspaceInfoOutput::Node(node_info::inspect_node_info(
                        node_info::InfoInput {
                            path: input.path,
                            full_command: input.full_command,
                        },
                        &backend_config,
                    )?))
                }
            }
        })
        .await?
    }
}

/// Request payload for the unified Host `info` operation.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceInfoInput {
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    #[serde(default)]
    pub full_command: bool,
    /// Only an interactive metadata viewer may request a data-only legacy Server snapshot.
    /// Ignored when the resolved workspace is a Velocity Node.
    #[serde(default)]
    pub allow_legacy: bool,
    /// Explicitly rejects Velocity Node workspaces when the caller passed `--upgrade`.
    #[serde(default)]
    pub upgrade_requested: bool,
}

/// Domain-tagged inspection output reusing [`ServerInfo`] and [`NodeInfo`] without duplicating fields.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "domain", content = "info", rename_all = "snake_case")]
pub enum WorkspaceInfoOutput {
    Server(ServerInfo),
    Node(NodeInfo),
}

impl WorkspaceInfoOutput {
    pub fn domain(&self) -> HostDomain {
        match self {
            Self::Server(_) => HostDomain::Server,
            Self::Node(_) => HostDomain::Node,
        }
    }
}

/// Generated startup command preview shared by Server and Node inspection responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartCommand {
    pub directory: String,
    pub executable: String,
    pub arguments: Vec<String>,
    pub windows: bool,
}

impl From<server_launch::CommandDescription> for StartCommand {
    fn from(command: server_launch::CommandDescription) -> Self {
        Self {
            directory: command.directory.display().to_string(),
            executable: command.executable,
            arguments: command.arguments,
            windows: command.windows,
        }
    }
}

impl From<node_config::CommandDescription> for StartCommand {
    fn from(command: node_config::CommandDescription) -> Self {
        Self {
            directory: command.directory.display().to_string(),
            executable: command.executable,
            arguments: command.arguments,
            windows: command.windows,
        }
    }
}
