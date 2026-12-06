//! 3-state workspace manifest (`<meta_dir>/<app>.json` v2 with v1 compatibility),
//! Remote stub storage (`<meta_dir>/remote.json` v1 with legacy v3 fallback),
//! strict cross-type conversion gates, and shared `WorkspaceLock` coordination.

use std::{
    collections::HashSet,
    fmt,
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use kacco_exec::operation::Connection;
use kacco_lib::local::{
    managed::journal::WorkspaceLock,
    mc::server::{MinecraftServer, MinecraftServerError},
    node::{NodeWorkspace, NodeWorkspaceError},
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

mod resolve;
pub use resolve::*;

/// Current schema version written to `<meta_dir>/<app>.json`.
pub const WORKSPACE_MANIFEST_VERSION: u32 = 2;

/// Current schema version written to `<meta_dir>/remote.json`.
pub const REMOTE_REGISTRATION_VERSION: u32 = 1;

const LEGACY_MANIFEST_VERSION: u32 = 1;
const LEGACY_REMOTE_SERVER_VERSION: u32 = 3;

/// Top-level workspace kind persisted in `<meta_dir>/<app>.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Server,
    Node,
    Remote,
}

impl Kind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Server => "Minecraft Server",
            Self::Node => "Velocity Node",
            Self::Remote => "Remote",
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Executable local workspace domain residing on the target Host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HostDomain {
    Server,
    Node,
}

impl HostDomain {
    pub const fn kind(self) -> Kind {
        match self {
            Self::Server => Kind::Server,
            Self::Node => Kind::Node,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Server => "Minecraft Server",
            Self::Node => "Velocity Node",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Node => "node",
        }
    }
}

impl fmt::Display for HostDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

impl From<HostDomain> for Kind {
    fn from(domain: HostDomain) -> Self {
        domain.kind()
    }
}

/// Pure connection pointer persisted in `<meta_dir>/remote.json` (v1).
/// Never caches whether the remote Host directory is a Server or a Node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Remote {
    version: u32,
    ssh: String,
    #[serde(default, alias = "ssh_mcpmd")]
    ssh_daemon: Option<String>,
    pub path: String,
}

impl Remote {
    pub fn new(connection: Connection, path: String) -> Result<Self> {
        let remote = Self {
            version: REMOTE_REGISTRATION_VERSION,
            ssh: connection.ssh,
            ssh_daemon: connection.daemon,
            path,
        };
        remote.validate_version(REMOTE_REGISTRATION_VERSION, "remote.json")?;
        Ok(remote)
    }

    pub fn connection(&self) -> Connection {
        let mut connection = Connection::new(self.ssh.clone(), self.ssh_daemon.clone());
        let layout = kacco_lib::config::layout::current();
        if layout.app_name() != kacco_lib::config::layout::DEFAULT_APP_NAME {
            connection = connection.with_app_name(layout.app_name());
        }
        connection
    }

    fn validate_version(&self, expected_version: u32, filename: &str) -> Result<()> {
        ensure!(
            self.version == expected_version,
            "unsupported Remote {filename} version {}; expected {expected_version}",
            self.version
        );
        ensure!(
            !self.path.trim().is_empty() && !self.path.contains('\0'),
            "remote workspace directory must be nonempty and contain no NUL"
        );
        ensure!(
            !self.ssh.trim().is_empty() && !self.ssh.contains('\0'),
            "SSH connection command must be nonempty and contain no NUL"
        );
        Ok(())
    }

    /// Loads Remote connection data from `<meta_dir>/remote.json` (v1), falling back to legacy
    /// v3 `<meta_dir>/server.json` only when the workspace manifest is legacy v1 `"remote"`.
    pub fn load(root: &Path) -> Result<Self> {
        let (kind, manifest_version) = kind_with_manifest_version(root)?;
        ensure!(
            kind == Kind::Remote,
            "workspace {root:?} is a {kind} workspace, not a Remote workspace"
        );
        Self::load_for_manifest(root, manifest_version)
    }

    pub(crate) fn load_for_manifest(root: &Path, manifest_version: Option<u32>) -> Result<Self> {
        let layout = kacco_lib::config::layout::current();
        let remote_path = layout.meta_path(root, "remote.json");
        match fs::read(&remote_path) {
            Ok(bytes) => {
                let remote: Self = serde_json::from_slice(&bytes)
                    .with_context(|| format!("invalid Remote registration {remote_path:?}"))?;
                remote.validate_version(REMOTE_REGISTRATION_VERSION, "remote.json")?;
                return Ok(remote);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if fs::symlink_metadata(&remote_path).is_ok() {
                    return Err(error).with_context(|| {
                        format!("failed to read Remote registration {remote_path:?}")
                    });
                }
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("failed to read Remote registration {remote_path:?}"));
            }
        }

        if manifest_version == Some(LEGACY_MANIFEST_VERSION) {
            let legacy_path = layout.meta_path(root, "server.json");
            let bytes = fs::read(&legacy_path).with_context(|| {
                format!("failed to read legacy Remote registration {legacy_path:?}")
            })?;
            let remote: Self = serde_json::from_slice(&bytes)
                .with_context(|| format!("invalid legacy Remote registration {legacy_path:?}"))?;
            remote.validate_version(LEGACY_REMOTE_SERVER_VERSION, "server.json")?;
            return Ok(remote);
        }

        bail!("missing Remote registration {remote_path:?}");
    }
}

/// Reads the workspace kind from `<meta_dir>/<app>.json` (v2 or legacy v1).
///
/// When the manifest is absent:
/// - If `<meta_dir>/node.json`, `node.toml`, or `<meta_dir>/remote.json` exists, fails closed
///   with [`WorkspaceError::MissingManifest`] rather than misclassifying as legacy `Server`.
/// - Otherwise preserves legacy compatibility as [`Kind::Server`].
pub fn kind(root: &Path) -> Result<Kind> {
    Ok(kind_with_manifest_version(root)?.0)
}

pub(crate) fn kind_with_manifest_version(root: &Path) -> Result<(Kind, Option<u32>)> {
    if let Some((kind, version)) = read_manifest(root)? {
        return Ok((kind, Some(version)));
    }
    if let Some(marker) = missing_manifest_conflict(root, true)? {
        return Err(WorkspaceError::MissingManifest {
            path: root.to_owned(),
            marker,
        }
        .into());
    }
    Ok((Kind::Server, None))
}

/// Resolves the local Host domain (`Server` or `Node`), rejecting `Remote` workspaces and
/// optionally enforcing `expected`.
pub fn resolve_host_domain(root: &Path, expected: Option<HostDomain>) -> Result<HostDomain> {
    let actual = match kind(root)? {
        Kind::Server => HostDomain::Server,
        Kind::Node => HostDomain::Node,
        Kind::Remote => {
            return Err(WorkspaceError::RemoteTargetNotLocal {
                path: root.to_owned(),
                expected,
            }
            .into());
        }
    };
    if let Some(expected) = expected
        && actual != expected
    {
        return Err(WorkspaceError::DomainMismatch {
            path: root.to_owned(),
            expected,
            actual,
        }
        .into());
    }
    Ok(actual)
}

/// Gate requiring `root` to be a local Host workspace matching `expected`.
pub fn require_host_domain(root: &Path, expected: HostDomain) -> Result<()> {
    resolve_host_domain(root, Some(expected)).map(|_| ())
}

/// Gate requiring `root` to be a local Minecraft Server workspace (rejects `Node` and `Remote`).
pub fn require_server(root: &Path) -> Result<()> {
    require_host_domain(root, HostDomain::Server)
}

/// Gate requiring `root` to be a local Velocity Node workspace (rejects `Server` and `Remote`).
pub fn require_node(root: &Path) -> Result<()> {
    require_host_domain(root, HostDomain::Node)
}

/// Gate used by initialization flows (`server.init`, `node.init`, `workspace.register_remote`).
///
/// Strictly forbids converting between `Server`, `Node`, and `Remote` (even with `--force`),
/// while allowing fresh uninitialized directories to become any kind and allowing a directory
/// containing only a user-authored `node.toml` (with no workspace metadata) to initialize as
/// `Kind::Node`.
pub fn require_init_kind(root: &Path, requested: Kind) -> Result<()> {
    if let Some((existing, _)) = read_manifest(root)? {
        ensure!(
            existing == requested,
            WorkspaceError::CrossTypeConversion {
                path: root.to_owned(),
                existing,
                requested,
            }
        );
        return Ok(());
    }

    let layout = kacco_lib::config::layout::current();
    let has_server_json = path_exists_symlink(&layout.meta_path(root, "server.json"))?;
    if has_server_json {
        ensure!(
            requested == Kind::Server,
            WorkspaceError::CrossTypeConversion {
                path: root.to_owned(),
                existing: Kind::Server,
                requested,
            }
        );
        return Ok(());
    }

    let check_node_toml = requested != Kind::Node;
    if let Some(marker) = missing_manifest_conflict(root, check_node_toml)? {
        return Err(WorkspaceError::MissingManifest {
            path: root.to_owned(),
            marker,
        }
        .into());
    }
    Ok(())
}

/// Validates that `path` is a missing directory (with an existing parent) or an existing empty
/// non-symlink directory, returning `(resolved_path, needs_create)`.
pub fn prepare_empty_directory(path: &Path, label: &str) -> Result<(PathBuf, bool)> {
    let path: PathBuf = std::path::absolute(path)
        .with_context(|| format!("failed to resolve {label} directory"))?
        .components()
        .collect();
    match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            ensure!(
                !metadata.file_type().is_symlink(),
                "{label} directory must not be a symbolic link: {path:?}"
            );
            ensure!(
                metadata.is_dir(),
                "{label} target is not a directory: {path:?}"
            );
            ensure!(
                fs::read_dir(&path)?.next().transpose()?.is_none(),
                "{label} directory is not empty: {path:?}"
            );
            Ok((fs::canonicalize(path)?, false))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let parent = path
                .parent()
                .with_context(|| format!("{label} target has no parent directory"))?;
            let parent = fs::canonicalize(parent)
                .with_context(|| format!("{label} parent directory must already exist"))?;
            ensure!(
                parent.is_dir(),
                "{label} parent is not a directory: {parent:?}"
            );
            Ok((
                parent.join(
                    path.file_name()
                        .with_context(|| format!("{label} target must name a directory"))?,
                ),
                true,
            ))
        }
        Err(error) => Err(error).with_context(|| format!("failed to inspect {label} target")),
    }
}

pub fn load_server(root: PathBuf) -> Result<MinecraftServer> {
    require_server(&root)?;
    MinecraftServer::load(root).map_err(MinecraftServerError::into_diagnostic)
}

pub fn inspect_server(root: PathBuf) -> Result<MinecraftServer> {
    require_server(&root)?;
    MinecraftServer::inspect(root).map_err(MinecraftServerError::into_diagnostic)
}

/// Requires a current Local Server registration without constructing runtime resources.
pub fn require_current_server(root: &Path) -> Result<()> {
    require_server(root)?;
    kacco_lib::local::mc::server::require_current_metadata(root)
        .map_err(MinecraftServerError::into_diagnostic)
}

/// Server initialization and scoped server operations cannot bypass a non-Server workspace or
/// an existing legacy server registration format.
pub fn require_current_server_if_registered(root: &Path) -> Result<()> {
    require_server(root)?;
    let path = kacco_lib::config::layout::current().meta_path(root, "server.json");
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("failed to inspect server registration"),
        Ok(_) => require_current_server(root),
    }
}

pub fn load_node(root: PathBuf) -> Result<NodeWorkspace> {
    require_node(&root)?;
    NodeWorkspace::load(root).map_err(NodeWorkspaceError::into_diagnostic)
}

pub fn inspect_node(root: PathBuf) -> Result<NodeWorkspace> {
    require_node(&root)?;
    NodeWorkspace::inspect(root).map_err(NodeWorkspaceError::into_diagnostic)
}

/// Requires a current Local Velocity Node registration (`node.json` v1).
pub fn require_current_node(root: &Path) -> Result<()> {
    require_node(root)?;
    kacco_lib::local::node::require_current_metadata(root)
        .map_err(NodeWorkspaceError::into_diagnostic)
}

/// Verifies current domain metadata (`server.json` v5 or `node.json` v1) for `domain`.
pub fn require_current_for_domain(root: &Path, domain: HostDomain) -> Result<()> {
    match domain {
        HostDomain::Server => require_current_server(root),
        HostDomain::Node => require_current_node(root),
    }
}

/// Serializes workspace registration writers across processes via `<meta_dir>/server.lock`.
/// Readers may observe an incomplete first registration, which fails closed rather than selecting
/// another type.
pub struct Writer {
    root: PathBuf,
    lock: WorkspaceLock,
}

impl Writer {
    pub fn acquire(root: &Path) -> Result<Self> {
        let writer = Self::acquire_unprepared(root)?;
        writer.ensure_gitignore()?;
        Ok(writer)
    }

    pub(crate) fn acquire_unprepared(root: &Path) -> Result<Self> {
        ensure!(
            root.is_dir(),
            "workspace must be an existing directory: {root:?}"
        );
        let lock = WorkspaceLock::acquire_write(root)
            .context("workspace registration is already being changed or cannot be locked")?;
        Ok(Self {
            root: root.to_owned(),
            lock,
        })
    }

    pub(crate) fn ensure_gitignore(&self) -> Result<()> {
        append_gitignore(&self.root)
    }

    pub(crate) fn lock(&self) -> &WorkspaceLock {
        &self.lock
    }

    pub(crate) fn discard_unpublished_directory(self) -> Result<()> {
        self.lock.discard_unpublished_directory()
    }

    /// Publishes `<meta_dir>/<app>.json` v2 (`"server"`), upgrading v1 `"local"` in place.
    /// May be called immediately after committing `<meta_dir>/server.json` under the write lock.
    pub fn mark_server(&self) -> Result<()> {
        match read_manifest(&self.root)? {
            Some((Kind::Server, WORKSPACE_MANIFEST_VERSION)) => Ok(()),
            Some((Kind::Server, _)) => self.write_manifest(Kind::Server, true),
            None => {
                if let Some(marker) = missing_manifest_conflict(&self.root, true)? {
                    return Err(WorkspaceError::MissingManifest {
                        path: self.root.clone(),
                        marker,
                    }
                    .into());
                }
                self.write_manifest(Kind::Server, false)
            }
            Some((other, _)) => Err(WorkspaceError::CrossTypeConversion {
                path: self.root.clone(),
                existing: other,
                requested: Kind::Server,
            }
            .into()),
        }
    }

    /// Publishes `<meta_dir>/<app>.json` v2 (`"node"`).
    /// May be called immediately after committing `<meta_dir>/node.json` under the write lock.
    pub fn mark_node(&self) -> Result<()> {
        match read_manifest(&self.root)? {
            Some((Kind::Node, WORKSPACE_MANIFEST_VERSION)) => Ok(()),
            None => {
                let layout = kacco_lib::config::layout::current();
                if path_exists_symlink(&layout.meta_path(&self.root, "server.json"))? {
                    return Err(WorkspaceError::CrossTypeConversion {
                        path: self.root.clone(),
                        existing: Kind::Server,
                        requested: Kind::Node,
                    }
                    .into());
                }
                if path_exists_symlink(&layout.meta_path(&self.root, "remote.json"))? {
                    return Err(WorkspaceError::MissingManifest {
                        path: self.root.clone(),
                        marker: "remote.json",
                    }
                    .into());
                }
                self.write_manifest(Kind::Node, false)
            }
            Some((other, _)) => Err(WorkspaceError::CrossTypeConversion {
                path: self.root.clone(),
                existing: other,
                requested: Kind::Node,
            }
            .into()),
        }
    }

    /// Writes `<meta_dir>/remote.json` v1 and `<meta_dir>/<app>.json` v2 (`"remote"`).
    /// Cross-type conversion from `Server` or `Node` is strictly forbidden, even with `--force`.
    pub fn remote(&self, remote: &Remote, force: bool) -> Result<()> {
        remote.validate_version(REMOTE_REGISTRATION_VERSION, "remote.json")?;
        require_init_kind(&self.root, Kind::Remote)?;

        let layout = kacco_lib::config::layout::current();
        let existing_manifest = read_manifest(&self.root)?;
        let remote_path = layout.meta_path(&self.root, "remote.json");
        let legacy_server_path = layout.meta_path(&self.root, "server.json");

        let remote_exists = inspect_regular_or_missing(&remote_path, "remote registration")?;
        let legacy_server_exists =
            inspect_regular_or_missing(&legacy_server_path, "legacy remote registration")?;
        let manifest_is_v1_remote =
            existing_manifest == Some((Kind::Remote, LEGACY_MANIFEST_VERSION));

        let registration_exists = remote_exists || (manifest_is_v1_remote && legacy_server_exists);
        ensure!(
            !registration_exists || force,
            "Remote registration already exists; use --force to replace its connection settings"
        );

        self.write("remote.json", remote, remote_exists && force)?;
        let manifest_replace = existing_manifest.is_some();
        if let Err(error) = self.write_manifest(Kind::Remote, manifest_replace) {
            if !remote_exists {
                fs::remove_file(&remote_path).context(
                    "failed to remove incomplete Remote registration after workspace manifest write failure",
                )?;
                return Err(error).context(
                    "failed to publish Remote workspace type; removed incomplete remote.json",
                );
            }
            return Err(error).context("failed to update Remote workspace manifest to v2");
        }
        if manifest_is_v1_remote && legacy_server_exists {
            match fs::remove_file(&legacy_server_path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error).context(
                        "Remote registration migrated to remote.json, but removing legacy server.json failed",
                    );
                }
            }
        }
        tracing::info!(workspace = %self.root.display(), "Remote workspace registration written");
        Ok(())
    }

    fn write_manifest(&self, kind: Kind, replace: bool) -> Result<()> {
        let layout = kacco_lib::config::layout::current();
        self.write(
            layout.workspace_manifest_name(),
            &ManifestV2 {
                version: WORKSPACE_MANIFEST_VERSION,
                kind,
            },
            replace,
        )
    }

    fn write(&self, name: &str, value: &impl Serialize, replace: bool) -> Result<()> {
        let directory = kacco_lib::config::layout::current().meta_dir(&self.root);
        let path = directory.join(name);
        let mut bytes = serde_json::to_vec_pretty(value)?;
        bytes.push(b'\n');
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        if replace {
            temporary.persist(&path).map_err(|error| error.error)?;
        } else {
            temporary
                .persist_noclobber(&path)
                .map_err(|error| error.error)?;
        }
        Ok(())
    }
}

/// Ensures `<meta_dir>/.gitignore` contains every bundled workspace ignore rule,
/// serialized under `<meta_dir>/server.lock`.
pub fn ensure_gitignore(root: &Path) -> Result<()> {
    let _writer = Writer::acquire(root)?;
    Ok(())
}

/// Typed workspace gate and manifest errors shared across Host operations.
#[derive(Debug, Error)]
pub enum WorkspaceError {
    #[error(
        "workspace target {path:?} is a Remote workspace; this operation requires a local {} workspace (chained Remote workspaces are not supported)",
        expected.map_or("Host", HostDomain::label)
    )]
    RemoteTargetNotLocal {
        path: PathBuf,
        expected: Option<HostDomain>,
    },
    #[error(
        "workspace {path:?} is a {actual} workspace; this operation requires a {expected} workspace"
    )]
    DomainMismatch {
        path: PathBuf,
        expected: HostDomain,
        actual: HostDomain,
    },
    #[error(
        "cannot convert existing {existing} workspace at {path:?} into a {requested} workspace (cross-type conversion is forbidden even with --force)"
    )]
    CrossTypeConversion {
        path: PathBuf,
        existing: Kind,
        requested: Kind,
    },
    #[error(
        "workspace manifest is missing at {path:?}, but {marker} exists; refusing to treat this directory as a legacy Minecraft Server workspace"
    )]
    MissingManifest {
        path: PathBuf,
        marker: &'static str,
    },
}

// Single manifest codec (reads v1 and v2; writes v2 only).

#[derive(Serialize)]
struct ManifestV2 {
    version: u32,
    #[serde(rename = "type")]
    kind: Kind,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestDocument {
    version: u32,
    #[serde(rename = "type")]
    kind: String,
}

fn read_manifest(root: &Path) -> Result<Option<(Kind, u32)>> {
    let layout = kacco_lib::config::layout::current();
    let manifest_name = layout.workspace_manifest_name();
    let path = layout.meta_path(root, manifest_name);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            // A dangling symlink is an existing invalid marker, not an absent manifest.
            match fs::symlink_metadata(&path) {
                Err(meta_err) if meta_err.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(meta_err) => {
                    return Err(meta_err)
                        .with_context(|| format!("failed to inspect workspace manifest {path:?}"));
                }
                Ok(_) => {
                    return Err(error)
                        .with_context(|| format!("failed to read workspace manifest {path:?}"));
                }
            }
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to read workspace manifest {path:?}"));
        }
    };
    let document: ManifestDocument = serde_json::from_slice(&bytes)
        .with_context(|| format!("invalid workspace manifest {path:?}"))?;
    let kind = match document.version {
        LEGACY_MANIFEST_VERSION => match document.kind.as_str() {
            "local" => Kind::Server,
            "remote" => Kind::Remote,
            other => bail!(
                "invalid v1 {manifest_name} type {other:?}; expected \"local\" or \"remote\" ({path:?})"
            ),
        },
        WORKSPACE_MANIFEST_VERSION => match document.kind.as_str() {
            "server" => Kind::Server,
            "node" => Kind::Node,
            "remote" => Kind::Remote,
            other => bail!(
                "invalid v2 {manifest_name} type {other:?}; expected \"server\", \"node\", or \"remote\" ({path:?})"
            ),
        },
        version => bail!(
            "unsupported {manifest_name} version {version}; expected {LEGACY_MANIFEST_VERSION} or {WORKSPACE_MANIFEST_VERSION} ({path:?})"
        ),
    };
    Ok(Some((kind, document.version)))
}

fn missing_manifest_conflict(root: &Path, check_node_toml: bool) -> Result<Option<&'static str>> {
    let layout = kacco_lib::config::layout::current();
    if path_exists_symlink(&layout.meta_path(root, "node.json"))? {
        return Ok(Some("node.json"));
    }
    if path_exists_symlink(&layout.meta_path(root, "remote.json"))? {
        return Ok(Some("remote.json"));
    }
    if check_node_toml && path_exists_symlink(&root.join("node.toml"))? {
        return Ok(Some("node.toml"));
    }
    Ok(None)
}

fn path_exists_symlink(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).with_context(|| format!("failed to inspect {path:?}")),
    }
}

fn inspect_regular_or_missing(path: &Path, label: &str) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            ensure!(
                !metadata.is_dir(),
                "{label} path is a directory: {path:?}"
            );
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).with_context(|| format!("failed to inspect existing {label}")),
    }
}

/// Ensures `<meta_dir>/.gitignore` contains every bundled ignore rule without duplicating existing
/// entries. The caller holds the workspace registration lock.
fn append_gitignore(root: &Path) -> Result<()> {
    const RULES: &str = include_str!("../../config/workspace.gitignore");
    let layout = kacco_lib::config::layout::current();
    let path = layout.meta_path(root, ".gitignore");
    let mut file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(&path)
        .with_context(|| format!("failed to open workspace Git ignore file {path:?}"))?;
    let mut contents = Vec::new();
    file.read_to_end(&mut contents)
        .with_context(|| format!("failed to read workspace Git ignore file {path:?}"))?;
    let existing: HashSet<&[u8]> = gitignore_lines(&contents).collect();
    if existing.is_empty() {
        let mut to_append = Vec::new();
        if !contents.is_empty() && !contents.ends_with(b"\n") {
            to_append.push(b'\n');
        }
        let header = format!("# Added by {}\n\n", layout.app_name());
        to_append.extend_from_slice(header.as_bytes());
        to_append.extend_from_slice(RULES.as_bytes());
        if !to_append.ends_with(b"\n") {
            to_append.push(b'\n');
        }
        return file
            .write_all(&to_append)
            .with_context(|| format!("failed to write workspace Git ignore rules to {path:?}"));
    }
    let missing: Vec<&[u8]> = gitignore_lines(RULES.as_bytes())
        .filter(|line| !line.starts_with(b"#") && !existing.contains(line))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let mut to_append = Vec::new();
    if !contents.ends_with(b"\n") {
        to_append.push(b'\n');
    }
    for line in missing {
        to_append.extend_from_slice(line);
        to_append.push(b'\n');
    }
    file.write_all(&to_append)
        .with_context(|| format!("failed to append workspace Git ignore rules to {path:?}"))
}

/// Ignores blank lines and normalizes CRLF without changing nonblank line contents.
fn gitignore_lines(contents: &[u8]) -> impl Iterator<Item = &[u8]> {
    contents
        .split(|byte| *byte == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .filter(|line| !line.trim_ascii().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(root: &Path, name: &str) -> PathBuf {
        kacco_lib::config::layout::current().meta_path(root, name)
    }

    fn manifest_path(root: &Path) -> PathBuf {
        let layout = kacco_lib::config::layout::current();
        layout.meta_path(root, layout.workspace_manifest_name())
    }

    #[test]
    fn manifest_codec_supports_v2_v1_compat_and_rejects_ambiguous_missing_manifests() {
        // 1. Fresh empty directory falls back to legacy Server for reads, allows init as any kind.
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(kind(empty.path()).unwrap(), Kind::Server);
        require_init_kind(empty.path(), Kind::Server).unwrap();
        require_init_kind(empty.path(), Kind::Node).unwrap();
        require_init_kind(empty.path(), Kind::Remote).unwrap();

        // 2. v1 compatibility: "local" -> Server, "remote" -> Remote + legacy v3 server.json read.
        let v1_local = tempfile::tempdir().unwrap();
        fs::create_dir_all(meta(v1_local.path(), "")).unwrap();
        fs::write(manifest_path(v1_local.path()), br#"{"version":1,"type":"local"}"#).unwrap();
        assert_eq!(kind(v1_local.path()).unwrap(), Kind::Server);
        assert_eq!(
            resolve_host_domain(v1_local.path(), None).unwrap(),
            HostDomain::Server
        );

        let v1_remote = tempfile::tempdir().unwrap();
        fs::create_dir_all(meta(v1_remote.path(), "")).unwrap();
        fs::write(
            manifest_path(v1_remote.path()),
            br#"{"version":1,"type":"remote"}"#,
        )
        .unwrap();
        fs::write(
            meta(v1_remote.path(), "server.json"),
            br#"{"version":3,"ssh":"ssh user@legacy","ssh_mcpmd":"/bin/kaccod","path":"/srv/mc"}"#,
        )
        .unwrap();
        let info = inspect(v1_remote.path()).unwrap();
        assert_eq!(info.kind, Kind::Remote);
        assert_eq!(info.remote_path.as_deref(), Some("/srv/mc"));
        assert_eq!(
            info.connection.as_ref().map(|c| c.ssh.as_str()),
            Some("ssh user@legacy")
        );
        assert_eq!(
            info.connection.as_ref().and_then(|c| c.daemon.as_deref()),
            Some("/bin/kaccod")
        );

        // 3. v2 strict decoding: rejects "local" in v2, "server"/"node" in v1, unknown fields/versions.
        for bad in [
            r#"{"version":2,"type":"local"}"#,
            r#"{"version":1,"type":"server"}"#,
            r#"{"version":1,"type":"node"}"#,
            r#"{"version":2,"type":"node","extra":true}"#,
            r#"{"version":3,"type":"server"}"#,
        ] {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir_all(meta(dir.path(), "")).unwrap();
            fs::write(manifest_path(dir.path()), bad).unwrap();
            assert!(kind(dir.path()).is_err(), "expected failure for {bad}");
        }

        // 4. Missing manifest with node.json, node.toml, or remote.json never falls back to Server.
        for setup in ["node.json", "remote.json", "node.toml"] {
            let dir = tempfile::tempdir().unwrap();
            if setup == "node.toml" {
                fs::write(dir.path().join("node.toml"), "version = 1\n").unwrap();
            } else {
                fs::create_dir_all(meta(dir.path(), "")).unwrap();
                fs::write(meta(dir.path(), setup), "{}").unwrap();
            }
            let err = kind(dir.path()).unwrap_err();
            assert!(
                err.is::<WorkspaceError>(),
                "expected WorkspaceError::MissingManifest for {setup}, got {err:#}"
            );
            assert!(require_init_kind(dir.path(), Kind::Server).is_err());
            assert!(require_init_kind(dir.path(), Kind::Remote).is_err());
            if setup == "node.toml" {
                // Hand-authored node.toml without .mcpm/ metadata may initialize as Node.
                assert!(require_init_kind(dir.path(), Kind::Node).is_ok());
            } else {
                assert!(require_init_kind(dir.path(), Kind::Node).is_err());
            }
        }
    }

    #[test]
    fn cross_type_conversion_is_strictly_forbidden_even_with_force_and_remote_upgrades_cleanly() {
        let conn = Connection::new("ssh host", None);
        let remote = Remote::new(conn, "/srv/proxy".into()).unwrap();

        // Node -> Server / Remote forbidden.
        let node = tempfile::tempdir().unwrap();
        Writer::acquire(node.path()).unwrap().mark_node().unwrap();
        assert_eq!(kind(node.path()).unwrap(), Kind::Node);
        assert!(require_init_kind(node.path(), Kind::Server).is_err());
        assert!(require_server(node.path()).is_err());
        assert!(Writer::acquire(node.path()).unwrap().remote(&remote, true).is_err());

        // Server (v2) -> Node / Remote forbidden.
        let server = tempfile::tempdir().unwrap();
        Writer::acquire(server.path()).unwrap().mark_server().unwrap();
        assert_eq!(kind(server.path()).unwrap(), Kind::Server);
        assert!(require_init_kind(server.path(), Kind::Node).is_err());
        assert!(require_node(server.path()).is_err());
        assert!(Writer::acquire(server.path()).unwrap().remote(&remote, true).is_err());

        // Legacy Server (no manifest, only server.json) -> Node / Remote forbidden.
        let legacy_server = tempfile::tempdir().unwrap();
        fs::create_dir_all(meta(legacy_server.path(), "")).unwrap();
        fs::write(meta(legacy_server.path(), "server.json"), "{}").unwrap();
        assert!(require_init_kind(legacy_server.path(), Kind::Node).is_err());
        assert!(
            Writer::acquire(legacy_server.path())
                .unwrap()
                .remote(&remote, true)
                .is_err()
        );

        // Remote (v2 remote.json) -> Server / Node forbidden.
        let stub = tempfile::tempdir().unwrap();
        Writer::acquire(stub.path()).unwrap().remote(&remote, false).unwrap();
        assert_eq!(kind(stub.path()).unwrap(), Kind::Remote);
        assert!(meta(stub.path(), "remote.json").is_file());
        assert!(!meta(stub.path(), "server.json").exists());
        assert!(!meta(stub.path(), "node.json").exists());
        assert!(require_init_kind(stub.path(), Kind::Server).is_err());
        assert!(require_init_kind(stub.path(), Kind::Node).is_err());
        assert!(resolve_host_domain(stub.path(), None).is_err());

        // Legacy v1 remote stub: requires --force to replace, then migrates to v2 + remote.json and removes server.json.
        let v1_stub = tempfile::tempdir().unwrap();
        fs::create_dir_all(meta(v1_stub.path(), "")).unwrap();
        fs::write(manifest_path(v1_stub.path()), br#"{"version":1,"type":"remote"}"#).unwrap();
        fs::write(
            meta(v1_stub.path(), "server.json"),
            br#"{"version":3,"ssh":"ssh old","path":"/old"}"#,
        )
        .unwrap();
        assert!(Writer::acquire(v1_stub.path()).unwrap().remote(&remote, false).is_err());
        Writer::acquire(v1_stub.path()).unwrap().remote(&remote, true).unwrap();
        assert!(meta(v1_stub.path(), "remote.json").is_file());
        assert!(!meta(v1_stub.path(), "server.json").exists());
        let manifest_json: serde_json::Value =
            serde_json::from_slice(&fs::read(manifest_path(v1_stub.path())).unwrap()).unwrap();
        assert_eq!(manifest_json, serde_json::json!({"version": 2, "type": "remote"}));
        let loaded = inspect(v1_stub.path()).unwrap();
        assert_eq!(loaded.remote_path.as_deref(), Some("/srv/proxy"));
    }

    #[test]
    fn ensure_gitignore_appends_only_missing_rules_and_preserves_user_lines() {
        let root = tempfile::tempdir().unwrap();
        let meta_dir = kacco_lib::config::layout::current().meta_dir(root.path());
        fs::create_dir_all(&meta_dir).unwrap();
        let gitignore = meta_dir.join(".gitignore");

        let legacy = "\
# Added by kacco

/cache
/run";
        fs::write(&gitignore, legacy).unwrap();

        ensure_gitignore(root.path()).unwrap();
        let after_upgrade = fs::read_to_string(&gitignore).unwrap();
        assert!(after_upgrade.starts_with(&format!("{legacy}\n")));
        assert!(after_upgrade.ends_with('\n'));
        let lines: Vec<_> = after_upgrade.lines().collect();
        for rule in include_str!("../../config/workspace.gitignore")
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
        {
            assert_eq!(
                lines.iter().filter(|&&line| line.trim() == rule).count(),
                1,
                "expected bundled rule {rule:?} exactly once"
            );
        }

        ensure_gitignore(root.path()).unwrap();
        assert_eq!(fs::read(&gitignore).unwrap(), after_upgrade.as_bytes());

        let with_custom = format!("{after_upgrade}custom-rule\n");
        fs::write(&gitignore, &with_custom).unwrap();
        ensure_gitignore(root.path()).unwrap();
        assert_eq!(fs::read_to_string(&gitignore).unwrap(), with_custom);
    }
}
