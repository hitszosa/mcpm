//! Workspace inspection and explicit-connection precedence using the workspace codec.

use std::path::PathBuf;

use anyhow::Result;
use kacco_exec::operation::{self, Connection, Target};
use serde::{Deserialize, Serialize};

use super::{Kind, Remote};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceInfo {
    pub kind: Kind,
    pub connection: Option<Connection>,
    pub remote_path: Option<String>,
}

pub fn inspect(path: &std::path::Path) -> Result<WorkspaceInfo> {
    let (kind, manifest_version) = super::kind_with_manifest_version(path)?;
    match kind {
        Kind::Server | Kind::Node => Ok(WorkspaceInfo {
            kind,
            connection: None,
            remote_path: None,
        }),
        Kind::Remote => {
            let remote = Remote::load_for_manifest(path, manifest_version)?;
            Ok(WorkspaceInfo {
                kind: Kind::Remote,
                connection: Some(remote.connection()),
                remote_path: Some(remote.path),
            })
        }
    }
}

pub async fn resolve(path: PathBuf, ssh: Option<Connection>) -> Result<(Target, PathBuf)> {
    if let Some(connection) = ssh {
        return Ok((Target::Remote(connection), path));
    }
    let workspace = operation::execute::<crate::operations::workspace::Inspect>(
        crate::operations::workspace::InspectInput { path: path.clone() },
    )
    .await?;
    match (workspace.connection, workspace.remote_path) {
        (Some(connection), Some(path)) => Ok((Target::Remote(connection), PathBuf::from(path))),
        _ => Ok((Target::Local, path)),
    }
}
