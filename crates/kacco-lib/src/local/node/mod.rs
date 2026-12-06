//! Local Velocity node workspaces identified exclusively by `<meta_dir>/node.json`.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use thiserror::Error;

use crate::local::managed::journal::WorkspaceLock;

pub mod config;
pub mod metadata;
pub mod velocity_toml;

pub use metadata::{NODE_METADATA_VERSION, NodeIdentity, NodeMetadata};

/// Fixed artifact filename shared by Velocity installation and default `node.toml` configuration.
pub const VELOCITY_JAR: &str = "velocity.jar";

/// A successfully loaded snapshot of a Velocity node workspace's declared metadata.
/// Loading does not inspect JARs or guarantee that the node can launch.
#[derive(Debug, Clone)]
pub struct NodeWorkspace {
    path: PathBuf,
    name: String,
    metadata: NodeMetadata,
    metadata_version: u32,
}

impl NodeWorkspace {
    /// Validates a prospective registration without creating directories or reading old metadata.
    pub(crate) fn registration_snapshot(
        path: PathBuf,
        metadata: NodeMetadata,
    ) -> Result<Self, NodeWorkspaceError> {
        let name = directory_name(&path)?;
        Ok(Self {
            path,
            name,
            metadata,
            metadata_version: NODE_METADATA_VERSION,
        })
    }

    /// Opens current node metadata from `<path>/<meta_dir>/node.json`.
    pub fn load(path: impl Into<PathBuf>) -> Result<Self, NodeWorkspaceError> {
        Self::inspect(path)
    }

    /// Inspects current node metadata without modifying the filesystem.
    pub fn inspect(path: impl Into<PathBuf>) -> Result<Self, NodeWorkspaceError> {
        let registration = inspect_metadata(path)?;
        require_current_version(&registration)?;
        Ok(Self {
            path: registration.path,
            name: registration.name,
            metadata: registration.metadata,
            metadata_version: registration.metadata_version,
        })
    }

    /// Records metadata in an existing node root and returns its loaded snapshot.
    /// Creates `<meta_dir>` as needed and refuses to overwrite an existing `node.json`.
    pub fn create(
        path: impl Into<PathBuf>,
        metadata: NodeMetadata,
    ) -> Result<Self, NodeWorkspaceError> {
        Self::write(path.into(), metadata, false)
    }

    /// Atomically replaces node metadata after validation. Failed writes preserve the old file.
    pub fn replace(
        path: impl Into<PathBuf>,
        metadata: NodeMetadata,
    ) -> Result<Self, NodeWorkspaceError> {
        Self::write(path.into(), metadata, true)
    }

    /// Saves metadata while the caller already holds an exclusive [`WorkspaceLock`].
    pub fn save_locked(
        path: PathBuf,
        metadata: NodeMetadata,
        lock: &WorkspaceLock,
        overwrite: bool,
    ) -> Result<Self, NodeWorkspaceError> {
        let name = directory_name(&path)?;
        let (metadata, bytes) = metadata::encode(&path, &metadata)?;
        Self::save_encoded_locked(path, name, metadata, &bytes, lock, overwrite)
    }

    fn write(
        path: PathBuf,
        metadata: NodeMetadata,
        overwrite: bool,
    ) -> Result<Self, NodeWorkspaceError> {
        let name = directory_name(&path)?;
        let (metadata, bytes) = metadata::encode(&path, &metadata)?;
        let lock = WorkspaceLock::acquire_write(&path)
            .map_err(|source| NodeWorkspaceError::Configuration { source })?;
        Self::save_encoded_locked(path, name, metadata, &bytes, &lock, overwrite)
    }

    fn save_encoded_locked(
        path: PathBuf,
        name: String,
        metadata: NodeMetadata,
        bytes: &[u8],
        lock: &WorkspaceLock,
        overwrite: bool,
    ) -> Result<Self, NodeWorkspaceError> {
        lock.ensure_write_for(&path, "saving node registration")
            .map_err(|source| NodeWorkspaceError::Configuration { source })?;
        WorkspaceLock::require_clean(&path)
            .map_err(|source| NodeWorkspaceError::Configuration { source })?;
        if overwrite {
            require_current_version(&inspect_metadata(path.clone())?)?;
        }
        metadata::publish(&path, bytes, overwrite)?;
        Ok(Self {
            path,
            name,
            metadata,
            metadata_version: NODE_METADATA_VERSION,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Node directory name, including when opened using `.` or `..`.
    /// Non-UTF-8 names are displayed with replacement characters.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn metadata(&self) -> &NodeMetadata {
        &self.metadata
    }

    pub fn metadata_path(&self) -> PathBuf {
        crate::config::layout::current().meta_path(&self.path, "node.json")
    }

    pub fn metadata_version(&self) -> u32 {
        self.metadata_version
    }
}

/// Reads node registration data only from `<path>/<meta_dir>/node.json`.
pub fn inspect_metadata(
    path: impl Into<PathBuf>,
) -> Result<NodeMetadataSnapshot, NodeWorkspaceError> {
    let path = path.into();
    let name = directory_name(&path)?;
    let manifest = crate::config::layout::current().meta_path(&path, "node.json");
    let bytes = fs::read(&manifest).map_err(|source| NodeWorkspaceError::ReadMetadata {
        path: manifest.clone(),
        source,
    })?;
    let metadata = metadata::decode(&manifest, &bytes)?;
    let metadata_version = metadata.version;
    Ok(NodeMetadataSnapshot {
        path,
        name,
        metadata,
        metadata_version,
    })
}

/// Data-only node registration inspection.
#[derive(Debug, Clone)]
pub struct NodeMetadataSnapshot {
    pub path: PathBuf,
    pub name: String,
    pub metadata: NodeMetadata,
    pub metadata_version: u32,
}

/// Verifies that `<path>/<meta_dir>/node.json` exists and matches [`NODE_METADATA_VERSION`].
pub fn require_current_metadata(path: &Path) -> Result<(), NodeWorkspaceError> {
    require_current_version(&inspect_metadata(path)?)
}

fn require_current_version(
    registration: &NodeMetadataSnapshot,
) -> Result<(), NodeWorkspaceError> {
    if registration.metadata_version != NODE_METADATA_VERSION {
        return Err(NodeWorkspaceError::UnsupportedVersion {
            path: crate::config::layout::current().meta_path(&registration.path, "node.json"),
            version: registration.metadata_version,
        });
    }
    Ok(())
}

fn directory_name(path: &Path) -> Result<String, NodeWorkspaceError> {
    let metadata = fs::metadata(path).map_err(|source| NodeWorkspaceError::InspectDirectory {
        path: path.to_owned(),
        source,
    })?;
    if !metadata.is_dir() {
        return Err(NodeWorkspaceError::NotDirectory {
            path: path.to_owned(),
        });
    }
    let resolved =
        fs::canonicalize(path).map_err(|source| NodeWorkspaceError::InspectDirectory {
            path: path.to_owned(),
            source,
        })?;
    Ok(path
        .file_name()
        .or_else(|| resolved.file_name())
        .unwrap_or(resolved.as_os_str())
        .to_string_lossy()
        .into_owned())
}

/// Errors returned while inspecting, decoding, or saving a local Velocity node workspace.
#[derive(Debug, Error)]
pub enum NodeWorkspaceError {
    #[error("unsupported node metadata version {version} at {path:?}")]
    UnsupportedVersion { path: PathBuf, version: u32 },
    #[error("node configuration cannot be changed")]
    Configuration {
        #[source]
        source: anyhow::Error,
    },
    #[error("failed to inspect node directory {path:?}")]
    InspectDirectory {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("node root {path:?} is not a directory")]
    NotDirectory { path: PathBuf },
    #[error("failed to read node metadata {path:?}")]
    ReadMetadata {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid node metadata {path:?}")]
    ParseMetadata {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("failed to serialize node metadata")]
    SerializeMetadata {
        #[source]
        source: serde_json::Error,
    },
    #[error("failed to write node metadata {path:?}")]
    WriteMetadata {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl NodeWorkspaceError {
    /// Converts to a diagnostic error without coupling library layers to frontend CLI commands.
    pub fn into_diagnostic(self) -> anyhow::Error {
        self.into()
    }
}
