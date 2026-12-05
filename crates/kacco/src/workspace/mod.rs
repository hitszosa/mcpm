//! Workspace type dispatch and Remote registration storage; local server metadata belongs to kacco.

use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use kacco_lib::local::mc::server::{MinecraftServer, MinecraftServerError, config::ServerLock};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use kacco_exec::operation::Connection;

mod resolve;
pub use resolve::*;
pub(crate) mod initialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Local,
    Remote,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    #[serde(rename = "type")]
    kind: Kind,
}

/// Connection data only; no copy of the remote server's Minecraft or loader metadata.
#[derive(Clone, Debug, Serialize, Deserialize)]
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
            version: 3,
            ssh: connection.ssh,
            ssh_daemon: connection.daemon,
            path,
        };
        remote.validate()?;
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

    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 3,
            "unsupported Remote server.json version {}; expected 3",
            self.version
        );
        ensure!(
            !self.path.trim().is_empty() && !self.path.contains('\0'),
            "remote server directory must be nonempty and contain no NUL"
        );
        ensure!(
            !self.ssh.trim().is_empty() && !self.ssh.contains('\0'),
            "SSH connection command must be nonempty and contain no NUL"
        );
        Ok(())
    }

    pub fn load(root: &Path) -> Result<Self> {
        let path = kacco_lib::config::layout::current().meta_path(root, "server.json");
        let bytes = fs::read(&path)
            .with_context(|| format!("failed to read Remote registration {path:?}"))?;
        let remote: Self = serde_json::from_slice(&bytes)
            .with_context(|| format!("invalid Remote registration {path:?}"))?;
        remote.validate()?;
        Ok(remote)
    }
}

/// Missing workspace manifest is the legacy Local layout; malformed existing files never fall back.
pub fn kind(root: &Path) -> Result<Kind> {
    let layout = kacco_lib::config::layout::current();
    let path = layout.meta_path(root, layout.workspace_manifest_name());
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            // A dangling link is an existing invalid marker, not a legacy layout.
            match fs::symlink_metadata(&path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Kind::Local),
                Err(error) => {
                    return Err(error)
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
    let manifest: Manifest = serde_json::from_slice(&bytes)
        .with_context(|| format!("invalid workspace manifest {path:?}"))?;
    ensure!(
        manifest.version == 1,
        "unsupported {} version {}; expected 1 ({path:?})",
        layout.workspace_manifest_name(),
        manifest.version
    );
    Ok(manifest.kind)
}

/// All remote handlers and local operations use this gate; it never starts a connection.
pub fn require_local(root: &Path) -> Result<()> {
    ensure!(
        kind(root)? == Kind::Local,
        WorkspaceError::RemoteTargetNotLocal {
            path: root.to_owned()
        }
    );
    Ok(())
}

pub fn load_local(root: PathBuf) -> Result<MinecraftServer> {
    require_local(&root)?;
    MinecraftServer::load(root).map_err(MinecraftServerError::into_diagnostic)
}

pub fn inspect_local(root: PathBuf) -> Result<MinecraftServer> {
    require_local(&root)?;
    MinecraftServer::inspect(root).map_err(MinecraftServerError::into_diagnostic)
}

/// Requires a current Local registration without constructing runtime resources.
pub fn require_current(root: &Path) -> Result<()> {
    require_local(root)?;
    kacco_lib::local::mc::server::require_current_metadata(root)
        .map_err(MinecraftServerError::into_diagnostic)
}

/// Initialization may create registration, but cannot bypass an existing legacy format.
pub fn require_current_if_registered(root: &Path) -> Result<()> {
    let path = kacco_lib::config::layout::current().meta_path(root, "server.json");
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("failed to inspect server registration"),
        Ok(_) => require_current(root),
    }
}

/// Serializes workspace registration writers across processes via `<meta_dir>/server.lock`.
/// Readers may observe an incomplete first registration, which fails closed rather than selecting
/// another type.
pub struct Writer {
    root: PathBuf,
    lock: ServerLock,
}

impl Writer {
    pub fn acquire(root: &Path) -> Result<Self> {
        let writer = Self::acquire_unprepared(root)?;
        append_gitignore(root)?;
        Ok(writer)
    }

    fn acquire_unprepared(root: &Path) -> Result<Self> {
        ensure!(
            root.is_dir(),
            "workspace must be an existing directory: {root:?}"
        );
        let lock = ServerLock::acquire_write(root)
            .context("workspace registration is already being changed or cannot be locked")?;
        Ok(Self {
            root: root.to_owned(),
            lock,
        })
    }

    pub(crate) fn lock(&self) -> &ServerLock {
        &self.lock
    }

    pub fn mark_local(&self) -> Result<()> {
        require_local(&self.root)?;
        let layout = kacco_lib::config::layout::current();
        if !layout
            .meta_path(&self.root, layout.workspace_manifest_name())
            .exists()
        {
            self.mark(Kind::Local)?;
        }
        Ok(())
    }

    fn mark(&self, kind: Kind) -> Result<()> {
        let layout = kacco_lib::config::layout::current();
        self.write(
            layout.workspace_manifest_name(),
            &Manifest { version: 1, kind },
            false,
        )
    }

    /// Type conversion is deliberately excluded, including with --force.
    pub fn remote(&self, remote: &Remote, force: bool) -> Result<()> {
        remote.validate()?;
        let layout = kacco_lib::config::layout::current();
        let marker_exists = layout
            .meta_path(&self.root, layout.workspace_manifest_name())
            .try_exists()?;
        let server = layout.meta_path(&self.root, "server.json");
        let server_exists = match fs::symlink_metadata(&server) {
            Ok(metadata) => {
                ensure!(
                    !metadata.is_dir(),
                    "server configuration path is a directory: {server:?}"
                );
                true
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => {
                return Err(error).context("failed to inspect existing server registration");
            }
        };
        let existing_kind = kind(&self.root)?;
        ensure!(
            !(existing_kind == Kind::Local && (marker_exists || server_exists)),
            "cannot convert a Local workspace to Remote with server init, even with --force"
        );
        ensure!(
            !server_exists || force,
            "Remote registration already exists; use --force to replace its connection settings"
        );
        self.write("server.json", remote, force)?;
        if !marker_exists && let Err(error) = self.mark(Kind::Remote) {
            // No previous registration existed, and the writer lock is still held.
            fs::remove_file(&server).context(
                "failed to remove incomplete Remote registration after workspace manifest write failure",
            )?;
            return Err(error).context(
                "failed to publish Remote workspace type; removed incomplete server.json",
            );
        }
        tracing::info!(workspace = %self.root.display(), "Remote workspace registration written");
        Ok(())
    }

    fn write(&self, name: &str, value: &impl Serialize, replace: bool) -> Result<()> {
        let directory = kacco_lib::config::layout::current().meta_dir(&self.root);
        let path = directory.join(name);
        let mut bytes = serde_json::to_vec_pretty(value)?;
        bytes.push(b'\n');
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        temporary.write_all(&bytes)?;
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

#[derive(Debug, Error)]
enum WorkspaceError {
    #[error(
        "server target {path:?} is a Remote workspace; this operation requires a Local Server (chained Remote workspaces are not supported)"
    )]
    RemoteTargetNotLocal { path: PathBuf },
}

#[cfg(test)]
mod tests {
    use super::*;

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
