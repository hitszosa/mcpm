//! Shared workspace coordination lock (`<meta_dir>/server.lock`) and durable multi-file atomic
//! publication journal engine (`<meta_dir>/launch-publication.json`) with rollback recovery.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Allowed workspace configuration targets tracked by a v1 recovery journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalTarget {
    /// `<meta_dir>/server.json` (Minecraft server registration).
    Metadata,
    /// `<root>/launch.toml` (Minecraft server launch structure).
    Launch,
    /// `<root>/conf.toml` (Minecraft server user settings).
    Conf,
    /// `<meta_dir>/node.json` (Velocity node registration).
    NodeMetadata,
    /// `<root>/node.toml` (Velocity node single-file configuration).
    NodeConfig,
}

impl JournalTarget {
    /// Resolves this journal target's concrete path under `root`.
    pub fn path(self, root: &Path) -> PathBuf {
        match self {
            Self::Metadata => crate::config::layout::current().meta_path(root, "server.json"),
            Self::Launch => root.join("launch.toml"),
            Self::Conf => root.join("conf.toml"),
            Self::NodeMetadata => crate::config::layout::current().meta_path(root, "node.json"),
            Self::NodeConfig => root.join("node.toml"),
        }
    }

    const fn is_node_target(self) -> bool {
        matches!(self, Self::NodeMetadata | Self::NodeConfig)
    }
}

/// One atomic file transition (preimage and replacement bytes) stored in the recovery journal.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalChange {
    pub target: JournalTarget,
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
}

/// Writes the v1 recovery journal, installs all `files` atomically, removes the journal,
/// and syncs `<meta_dir>`. Any failure during installation automatically rolls back all
/// preimages and preserves both error chains via [`PublicationRecoveryError`] if rollback fails.
pub(crate) fn commit_journal(
    root: &Path,
    lock: &WorkspaceLock,
    files: Vec<JournalChange>,
) -> Result<Vec<JournalChange>> {
    lock.ensure_write_for(root, "configuration publication")?;
    validate_changes(&files)?;
    let journal = Journal { version: 1, files };
    let path = journal_path(root);
    let bytes =
        serde_json::to_vec(&journal).context("failed to encode configuration recovery journal")?;
    replace(&path, &bytes).context("failed to prepare configuration recovery journal")?;
    let outcome = (|| -> Result<()> {
        for change in &journal.files {
            install(&change.target.path(root), change.after.as_deref())?;
        }
        fs::remove_file(&path).context("failed to finish configuration publication")?;
        Ok(())
    })();
    if let Err(source) = outcome {
        if let Err(recovery) = recover(root) {
            return Err(PublicationRecoveryError {
                errors: kacco_exec::error::CombinedError::new(source, recovery),
                journal: path,
            }
            .into());
        }
        return Err(source)
            .context("configuration publication failed; previous file contents were restored");
    }
    sync_directory(&crate::config::layout::current().meta_dir(root)).context(
        "configuration files were committed, but synchronizing the commit marker failed; inspect the installed files before retrying",
    )?;
    Ok(journal.files)
}

/// Recovers a pending configuration publication journal while holding an exclusive
/// [`WorkspaceLock`].
///
/// Returns `Ok(true)` if a pending journal existed and its preimages were restored, or
/// `Ok(false)` if no pending journal was present.
pub fn recover_if_pending(root: &Path, lock: &WorkspaceLock) -> Result<bool> {
    lock.ensure_write_for(root, "configuration recovery")?;
    recover(root).context("failed to recover interrupted configuration publication")
}

/// Preserves both independent error chains if automatic rollback also fails.
#[derive(Debug, Error)]
#[error(
    "configuration publication and recovery failed; retry the interrupted operation to recover from {journal:?}"
)]
pub struct PublicationRecoveryError {
    #[source]
    pub errors: kacco_exec::error::CombinedError,
    pub journal: PathBuf,
}

/// An interrupted v1 configuration publication journal blocks reads and new commits until recovered.
#[derive(Debug, Error)]
#[error("interrupted configuration publication requires explicit recovery from {journal:?}")]
pub struct PendingPublication {
    pub journal: PathBuf,
}

/// Short-lived coordination lock on `<meta_dir>/server.lock` serializing workspace configuration
/// writes, launch preparation/startup critical sections, and consistent reads across both Server
/// and Node workspaces.
pub struct WorkspaceLock {
    _file: Option<File>,
    root: PathBuf,
    write: bool,
    created_directory: bool,
}

impl WorkspaceLock {
    /// Acquires a shared read lock on `<meta_dir>/server.lock` with zero disk writes.
    ///
    /// If `<meta_dir>/server.lock` does not exist yet, neither `<meta_dir>/` nor the lock file
    /// is created; pending publication journals are still rejected.
    pub fn acquire_read(root: &Path) -> Result<Self> {
        let canonical_root = resolve_root(root)?;
        let lock_path = workspace_lock_path(&canonical_root);
        let file = match fs::symlink_metadata(&lock_path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Ok(meta) => {
                ensure!(
                    meta.is_file(),
                    "workspace lock path is not a regular file: {lock_path:?}"
                );
                Some(open_existing_shared(&lock_path)?)
            }
            Err(error) => return Err(error).context("failed to inspect workspace lock"),
        };
        Self::require_clean(&canonical_root)?;
        Ok(Self {
            _file: file,
            root: canonical_root,
            write: false,
            created_directory: false,
        })
    }

    /// Acquires a real OS shared lock on an existing `<meta_dir>/server.lock` without creating
    /// files or checking for pending journals. Fails if `<meta_dir>/server.lock` does not exist.
    pub fn acquire_existing_read(root: &Path) -> Result<Self> {
        let canonical_root = resolve_root(root)?;
        let lock_path = workspace_lock_path(&canonical_root);
        match fs::symlink_metadata(&lock_path) {
            Ok(meta) => ensure!(
                meta.is_file(),
                "workspace lock path is not a regular file: {lock_path:?}"
            ),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                bail!("workspace lock file does not exist: {lock_path:?}");
            }
            Err(error) => return Err(error).context("failed to inspect workspace lock"),
        }
        let file = open_existing_shared(&lock_path)?;
        Ok(Self {
            _file: Some(file),
            root: canonical_root,
            write: false,
            created_directory: false,
        })
    }

    /// Acquires a shared read lock for `dry_run`, or an exclusive write lock plus clean-journal
    /// check when persisting configuration edits.
    pub fn acquire_for_edit(root: &Path, dry_run: bool) -> Result<Self> {
        if dry_run {
            Self::acquire_read(root)
        } else {
            let lock = Self::acquire_write(root)?;
            Self::require_clean(root)?;
            Ok(lock)
        }
    }

    /// Acquires an exclusive write lock on `<meta_dir>/server.lock`, creating `<meta_dir>/` as needed.
    ///
    /// Does not reject pending journals so recovery workflows can hold the write lock.
    pub fn acquire_write(root: &Path) -> Result<Self> {
        let canonical_root = resolve_root(root)?;
        let meta_dir = crate::config::layout::current().meta_dir(&canonical_root);
        let created_directory = match fs::create_dir(&meta_dir) {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => false,
            Err(error) => {
                return Err(error).context("failed to create workspace metadata directory");
            }
        };
        let meta = fs::symlink_metadata(&meta_dir)
            .context("failed to inspect workspace metadata directory")?;
        ensure!(
            meta.is_dir(),
            "workspace metadata path is not a regular directory: {meta_dir:?}"
        );
        let lock_path = workspace_lock_path(&canonical_root);
        match fs::symlink_metadata(&lock_path) {
            Ok(meta) => ensure!(
                meta.is_file(),
                "workspace lock path is not a regular file: {lock_path:?}"
            ),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("failed to inspect workspace lock"),
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW);
        }
        let file = options
            .open(&lock_path)
            .with_context(|| format!("failed to open workspace lock {lock_path:?}"))?;
        file.try_lock()
            .context("workspace is busy or cannot be locked")?;
        require_current_lock(&file, &lock_path)?;
        Ok(Self {
            _file: Some(file),
            root: canonical_root,
            write: true,
            created_directory,
        })
    }

    /// Removes a newly created metadata directory when initialization stopped before publication.
    /// Unlinks its lock while held. Contenders must verify that their handle is still current.
    pub fn discard_unpublished_directory(self) -> Result<()> {
        if !self.created_directory {
            return Ok(());
        }
        let directory = crate::config::layout::current().meta_dir(&self.root);
        let path = self.path();
        for entry in fs::read_dir(&directory)? {
            if entry?.path() != path {
                return Ok(());
            }
        }
        let file = self
            ._file
            .as_ref()
            .expect("new directories have a write lock");
        require_current_lock(file, &path)?;
        fs::remove_file(&path).context("failed to remove unpublished workspace lock")?;
        drop(self);
        match fs::remove_dir(&directory) {
            Ok(()) => Ok(()),
            // Another writer may have already started using the directory again.
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::NotFound
                ) =>
            {
                Ok(())
            }
            Err(error) => {
                Err(error).context("failed to remove unpublished workspace metadata directory")
            }
        }
    }

    /// Returns the canonical lock file path `<root>/<meta_dir>/server.lock`.
    pub fn path(&self) -> PathBuf {
        workspace_lock_path(&self.root)
    }

    /// Rejects operations when a pending configuration publication journal exists.
    pub fn require_clean(root: &Path) -> Result<()> {
        let path = journal_path(root);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error)
                .with_context(|| format!("failed to inspect configuration journal {path:?}")),
            Ok(_) => Err(PendingPublication { journal: path }.into()),
        }
    }

    pub(crate) fn ensure_held_for(&self, root: &Path, action: &str) -> Result<()> {
        let canonical = fs::canonicalize(root)
            .with_context(|| format!("failed to resolve workspace root {root:?}"))?;
        ensure!(
            self.root == canonical,
            "{action} lock belongs to {:?}, not {:?}",
            self.root,
            canonical
        );
        Ok(())
    }

    pub(crate) fn ensure_write_for(&self, root: &Path, action: &str) -> Result<()> {
        ensure!(self.write, "{action} requires an exclusive workspace lock");
        self.ensure_held_for(root, action)
    }

    #[cfg(test)]
    pub(crate) fn clone_handle(&self) -> Option<File> {
        self._file
            .as_ref()
            .map(|file| file.try_clone().expect("lock handle clones cleanly"))
    }
}

impl Drop for WorkspaceLock {
    fn drop(&mut self) {
        if let Some(file) = &self._file {
            // Closing one descriptor does not release a lock inherited by another process.
            if let Err(error) = file.unlock() {
                tracing::warn!(
                    path = %self.path().display(),
                    %error,
                    "failed to release workspace lock"
                );
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    version: u32,
    files: Vec<JournalChange>,
}

fn validate_changes(files: &[JournalChange]) -> Result<()> {
    ensure!(
        !files.is_empty() && files.len() <= 3,
        "unsupported configuration recovery journal"
    );
    let is_node = files[0].target.is_node_target();
    ensure!(
        files
            .iter()
            .all(|change| change.target.is_node_target() == is_node),
        "mixed workspace domains in configuration recovery journal"
    );
    for (index, change) in files.iter().enumerate() {
        ensure!(
            !files[..index]
                .iter()
                .any(|previous| previous.target == change.target),
            "duplicate recovery target"
        );
    }
    Ok(())
}

fn recover(root: &Path) -> Result<bool> {
    let path = journal_path(root);
    let Some(bytes) = existing(&path)? else {
        return Ok(false);
    };
    let journal: Journal =
        serde_json::from_slice(&bytes).context("invalid configuration recovery journal")?;
    ensure!(
        journal.version == 1,
        "unsupported configuration recovery journal"
    );
    validate_changes(&journal.files)?;
    for change in journal.files.iter().rev() {
        install(&change.target.path(root), change.before.as_deref())
            .context("failed to restore configuration preimage")?;
    }
    fs::remove_file(path).context("failed to remove recovered configuration journal")?;
    sync_directory(&crate::config::layout::current().meta_dir(root))?;
    Ok(true)
}

fn resolve_root(root: &Path) -> Result<PathBuf> {
    ensure!(
        root.is_dir(),
        "workspace root is not an existing directory: {root:?}"
    );
    fs::canonicalize(root).with_context(|| format!("failed to resolve workspace root {root:?}"))
}

pub(crate) fn workspace_lock_path(root: &Path) -> PathBuf {
    crate::config::layout::current().meta_path(root, "server.lock")
}

pub(crate) fn journal_path(root: &Path) -> PathBuf {
    crate::config::layout::current().meta_path(root, "launch-publication.json")
}

fn open_existing_shared(lock_path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options
        .open(lock_path)
        .with_context(|| format!("failed to open workspace lock {lock_path:?}"))?;
    file.try_lock_shared()
        .context("workspace is busy or cannot be locked")?;
    require_current_lock(&file, lock_path)?;
    Ok(file)
}

// An opener can hold the old file across a failed first initialization. A lease is
// valid only if it still refers to the lock at the workspace path.
#[cfg(unix)]
fn require_current_lock(file: &File, path: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;

    let locked = file.metadata()?;
    let current = fs::symlink_metadata(path).context("failed to recheck workspace lock")?;
    ensure!(
        (locked.dev(), locked.ino()) == (current.dev(), current.ino()),
        "workspace lock was replaced; retry the operation"
    );
    Ok(())
}

#[cfg(windows)]
fn require_current_lock(file: &File, path: &Path) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };

    fn identity(file: &File) -> io::Result<(u32, u32, u32)> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file is an open handle and info is writable for the duration of the call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ))
    }

    let current = File::open(path).context("failed to reopen workspace lock")?;
    ensure!(
        identity(file)? == identity(&current)?,
        "workspace lock was replaced; retry the operation"
    );
    Ok(())
}

pub(crate) fn existing(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            ensure!(
                metadata.is_file(),
                "configuration path is not a regular file: {path:?}"
            );
            Ok(Some(
                fs::read(path).with_context(|| format!("failed to read {path:?}"))?,
            ))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("failed to inspect {path:?}")),
    }
}

pub(crate) fn path_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).with_context(|| format!("failed to inspect {path:?}")),
    }
}

pub(crate) fn install(path: &Path, bytes: Option<&[u8]>) -> Result<()> {
    if let Some(bytes) = bytes {
        replace(path, bytes)
    } else {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).with_context(|| format!("failed to remove {path:?}")),
        }
        sync_directory(
            path.parent()
                .context("configuration target has no parent")?,
        )
    }
}

/// Atomically replaces `path` with `bytes` using a sibling temporary file, preserving existing
/// file permissions unless `force_owner_only` restricts Unix mode to `0o600`.
///
/// Rejects symlinks and non-regular existing targets, flushes file contents with `sync_all`,
/// atomically renames into place, and syncs the parent directory.
pub fn atomic_replace_preserving_permissions(
    path: &Path,
    bytes: &[u8],
    force_owner_only: bool,
) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let existing_permissions = match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(
                !meta.file_type().is_symlink(),
                "refusing to replace symlink {path:?}"
            );
            ensure!(
                meta.is_file(),
                "refusing to replace non-regular file {path:?}"
            );
            (!force_owner_only).then(|| meta.permissions())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).with_context(|| format!("failed to inspect {path:?}")),
    };

    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("failed to create temporary file in {parent:?}"))?;

    #[cfg(unix)]
    if force_owner_only {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(temporary.path(), fs::Permissions::from_mode(0o600))
            .with_context(|| format!("failed to restrict permissions on {path:?}"))?;
    }
    if let Some(permissions) = existing_permissions {
        fs::set_permissions(temporary.path(), permissions)
            .with_context(|| format!("failed to preserve permissions on {path:?}"))?;
    }

    temporary
        .write_all(bytes)
        .with_context(|| format!("failed to write temporary file for {path:?}"))?;
    temporary
        .as_file()
        .sync_all()
        .with_context(|| format!("failed to sync temporary file for {path:?}"))?;
    temporary
        .persist(path)
        .map_err(|error| error.error)
        .with_context(|| format!("failed to publish {path:?}"))?;
    sync_directory(parent)
}

pub(crate) fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    atomic_replace_preserving_permissions(path, bytes, false)
}

pub(crate) fn sync_directory(path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(path)?
        .sync_all()
        .with_context(|| format!("failed to synchronize directory {path:?}"))?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
pub(crate) fn write_test_journal(root: &Path, files: Vec<JournalChange>) {
    let journal = Journal { version: 1, files };
    replace(&journal_path(root), &serde_json::to_vec(&journal).unwrap()).unwrap();
}
