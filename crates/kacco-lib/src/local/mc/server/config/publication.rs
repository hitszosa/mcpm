//! Pure 3-file atomic transaction facade (`.mcpm/server.json`, `launch.toml`, `conf.toml`)
//! backed by [`crate::local::managed::journal`].

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use super::{ImportedSetting, LaunchConfig};
use crate::local::{
    managed::journal::{self, JournalChange, JournalTarget},
    mc::server::{MinecraftServer, MinecraftServerMetadata, metadata},
};

pub(super) use crate::local::managed::journal::existing;
pub use crate::local::managed::journal::{
    PendingPublication, PublicationRecoveryError, WorkspaceLock as ServerLock, recover_if_pending,
};

/// Transactional 3-file publication plan for `.mcpm/server.json`, `launch.toml`, and `conf.toml`.
pub struct Publication<'a> {
    pub identity: &'a MinecraftServerMetadata,
    pub launch: LaunchAction<'a>,
    pub conf: ConfAction<'a>,
    pub replace_existing: bool,
    pub recover_pending: bool,
}

/// Target transition for `launch.toml` within a [`Publication`].
pub enum LaunchAction<'a> {
    Keep,
    Write(&'a LaunchConfig),
    Remove,
}

/// Target transition for `conf.toml` within a [`Publication`].
pub enum ConfAction<'a> {
    Keep,
    Write(&'a str),
}

/// Actual filesystem outcome; suggestions are never silently applied to preserved conf.
#[derive(Debug)]
pub struct Published {
    pub server: MinecraftServer,
    pub created: Vec<PathBuf>,
    pub replaced: Vec<PathBuf>,
    pub preserved: Vec<PathBuf>,
    pub removed: Vec<PathBuf>,
    pub imported: Vec<ImportedSetting>,
    pub entry_configured: bool,
}

/// Atomically publishes `.mcpm/server.json` together with the requested `launch.toml` and
/// `conf.toml` transitions while the caller holds an exclusive [`ServerLock`].
///
/// A v1 journal is removed only after all target files have been installed. When
/// `plan.recover_pending` is `true`, any interrupted publication is rolled back first;
/// otherwise a pending journal is rejected immediately.
pub fn commit(root: &Path, lock: &ServerLock, plan: Publication<'_>) -> Result<Published> {
    ensure!(
        root.is_dir(),
        "server root is not an existing directory: {root:?}"
    );
    lock.ensure_write_for(root, "configuration publication")?;
    let (identity, metadata_bytes) = metadata::encode(root, plan.identity)?;
    let launch_bytes = match plan.launch {
        LaunchAction::Write(launch) => Some(launch.encode()?.into_bytes()),
        LaunchAction::Keep | LaunchAction::Remove => None,
    };
    let server = MinecraftServer::registration_snapshot(root.to_owned(), identity)?;
    if plan.recover_pending {
        recover_if_pending(root, lock).context(
            "failed to recover interrupted configuration publication; no files were modified",
        )?;
    } else {
        ServerLock::require_clean(root)?;
    }
    let old_metadata = existing(&JournalTarget::Metadata.path(root))?;
    let (old_launch, launch_exists, preserved_launch) = match plan.launch {
        LaunchAction::Keep => {
            let exists = journal::path_exists(&JournalTarget::Launch.path(root))?;
            (None, exists, exists)
        }
        LaunchAction::Write(_) | LaunchAction::Remove => {
            let old = existing(&JournalTarget::Launch.path(root))?;
            let exists = old.is_some();
            (old, exists, false)
        }
    };
    let (old_conf, preserved_conf) = match plan.conf {
        ConfAction::Keep => (None, journal::path_exists(&JournalTarget::Conf.path(root))?),
        ConfAction::Write(_) => (existing(&JournalTarget::Conf.path(root))?, false),
    };
    ensure!(
        plan.replace_existing || (old_metadata.is_none() && !launch_exists),
        "server registration or launch.toml already exists; use --force to import again"
    );
    let mut files = vec![JournalChange {
        target: JournalTarget::Metadata,
        before: old_metadata,
        after: Some(metadata_bytes),
    }];
    match plan.launch {
        LaunchAction::Keep => {}
        LaunchAction::Write(_) => {
            files.push(JournalChange {
                target: JournalTarget::Launch,
                before: old_launch,
                after: launch_bytes,
            });
        }
        LaunchAction::Remove => {
            if old_launch.is_some() {
                files.push(JournalChange {
                    target: JournalTarget::Launch,
                    before: old_launch,
                    after: None,
                });
            }
        }
    }
    match plan.conf {
        ConfAction::Keep => {}
        ConfAction::Write(text) => {
            files.push(JournalChange {
                target: JournalTarget::Conf,
                before: old_conf,
                after: Some(text.as_bytes().to_vec()),
            });
        }
    }
    let committed = journal::commit_journal(root, lock, files)?;
    let mut result = Published {
        server,
        created: Vec::new(),
        replaced: Vec::new(),
        preserved: Vec::new(),
        removed: Vec::new(),
        imported: Vec::new(),
        entry_configured: matches!(plan.launch, LaunchAction::Write(_)),
    };
    for change in committed {
        let destination = if change.after.is_none() {
            &mut result.removed
        } else if change.before.is_some() {
            &mut result.replaced
        } else {
            &mut result.created
        };
        destination.push(change.target.path(root));
    }
    if preserved_launch {
        result.preserved.push(JournalTarget::Launch.path(root));
    }
    if preserved_conf {
        result.preserved.push(JournalTarget::Conf.path(root));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::local::managed::journal::{
        install, journal_path, workspace_lock_path, write_test_journal,
    };

    #[test]
    fn interrupted_mixed_generation_is_rejected_by_readers_and_restored_on_import_recovery() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(crate::config::layout::current().meta_dir(root.path())).unwrap();
        write_test_journal(
            root.path(),
            vec![
                JournalChange {
                    target: JournalTarget::Metadata,
                    before: Some(b"old metadata".to_vec()),
                    after: Some(b"new metadata".to_vec()),
                },
                JournalChange {
                    target: JournalTarget::Launch,
                    before: None,
                    after: Some(b"new launch".to_vec()),
                },
                JournalChange {
                    target: JournalTarget::Conf,
                    before: Some(b"old conf".to_vec()),
                    after: Some(b"new conf".to_vec()),
                },
            ],
        );
        // Simulate interruption after two of the three files were replaced.
        install(
            &JournalTarget::Metadata.path(root.path()),
            Some(b"new metadata"),
        )
        .unwrap();
        install(
            &JournalTarget::Launch.path(root.path()),
            Some(b"new launch"),
        )
        .unwrap();
        install(&JournalTarget::Conf.path(root.path()), Some(b"old conf")).unwrap();
        assert!(ServerLock::acquire_read(root.path()).is_err());
        assert!(!workspace_lock_path(root.path()).exists());
        let lock = ServerLock::acquire_write(root.path()).unwrap();
        assert!(recover_if_pending(root.path(), &lock).unwrap());
        assert_eq!(
            fs::read(JournalTarget::Metadata.path(root.path())).unwrap(),
            b"old metadata"
        );
        assert_eq!(
            fs::read(JournalTarget::Conf.path(root.path())).unwrap(),
            b"old conf"
        );
        assert!(!JournalTarget::Launch.path(root.path()).exists());
        assert!(!journal_path(root.path()).exists());
        // Recovery is idempotent after every restored preimage.
        assert!(!recover_if_pending(root.path(), &lock).unwrap());
        drop(lock);

        let missing = root.path().join("does-not-exist");
        assert!(ServerLock::acquire_write(&missing).is_err());
        assert!(!missing.exists());

        let shared = ServerLock::acquire_read(root.path()).unwrap();
        assert!(recover_if_pending(root.path(), &shared).is_err());
        drop(shared);

        let other = tempfile::tempdir().unwrap();
        let other_lock = ServerLock::acquire_write(other.path()).unwrap();
        assert!(recover_if_pending(root.path(), &other_lock).is_err());
    }

    #[test]
    fn acquire_read_performs_zero_disk_writes_and_existing_read_enforces_real_os_lock() {
        let root = tempfile::tempdir().unwrap();
        let mcpm_dir = crate::config::layout::current().meta_dir(root.path());
        let lock_path = workspace_lock_path(root.path());

        let read_without_dir = ServerLock::acquire_read(root.path()).unwrap();
        assert!(!mcpm_dir.exists());
        assert!(!lock_path.exists());
        drop(read_without_dir);

        assert!(ServerLock::acquire_existing_read(root.path()).is_err());
        assert!(!mcpm_dir.exists());

        fs::create_dir(&mcpm_dir).unwrap();
        fs::write(journal_path(root.path()), b"{}").unwrap();
        assert!(ServerLock::acquire_read(root.path()).is_err());
        assert!(!lock_path.exists());
        fs::remove_file(journal_path(root.path())).unwrap();

        let read_without_file = ServerLock::acquire_read(root.path()).unwrap();
        assert!(!lock_path.exists());
        drop(read_without_file);

        let write = ServerLock::acquire_write(root.path()).unwrap();
        assert!(lock_path.is_file());
        let inherited = write.clone_handle().unwrap();
        assert!(ServerLock::acquire_read(root.path()).is_err());
        assert!(ServerLock::acquire_existing_read(root.path()).is_err());
        drop(write);

        let existing_shared = ServerLock::acquire_existing_read(root.path()).unwrap();
        let second_shared = ServerLock::acquire_read(root.path()).unwrap();
        assert!(ServerLock::acquire_write(root.path()).is_err());
        drop(second_shared);
        drop(existing_shared);

        let reacquired = ServerLock::acquire_write(root.path()).unwrap();
        drop(inherited);
        drop(reacquired);
    }

    #[test]
    fn commit_keep_conf_leaves_conf_unread_and_rejects_pending_journal_when_recovery_disabled() {
        use crate::local::{
            java::command::JavaEntry,
            mc::server::{
                SERVER_METADATA_VERSION, ServerLoader,
                config::{Arguments, Process},
            },
        };

        let root = tempfile::tempdir().unwrap();
        let conf_path = root.path().join("conf.toml");
        let conf_bytes = b"\xff# raw user bytes\r\n[not valid toml";
        fs::write(&conf_path, conf_bytes).unwrap();

        let identity = MinecraftServerMetadata {
            version: SERVER_METADATA_VERSION,
            minecraft_version: "1.21.1".into(),
            loader: ServerLoader::Vanilla,
        };
        let launch = LaunchConfig {
            version: 1,
            platform: None,
            process: Process::default(),
            jvm: Arguments::default(),
            entry: JavaEntry::Jar {
                path: "server.jar".into(),
            },
            application: Arguments::default(),
        };

        let lock = ServerLock::acquire_write(root.path()).unwrap();
        write_test_journal(
            root.path(),
            vec![JournalChange {
                target: JournalTarget::Metadata,
                before: None,
                after: Some(b"pending".to_vec()),
            }],
        );

        let plan = Publication {
            identity: &identity,
            launch: LaunchAction::Write(&launch),
            conf: ConfAction::Keep,
            replace_existing: true,
            recover_pending: false,
        };
        assert!(commit(root.path(), &lock, plan).is_err());
        assert!(journal_path(root.path()).exists());
        assert_eq!(fs::read(&conf_path).unwrap(), conf_bytes);

        assert!(recover_if_pending(root.path(), &lock).unwrap());
        let published = commit(
            root.path(),
            &lock,
            Publication {
                identity: &identity,
                launch: LaunchAction::Write(&launch),
                conf: ConfAction::Keep,
                replace_existing: true,
                recover_pending: false,
            },
        )
        .unwrap();
        assert!(published.entry_configured);
        assert!(published.imported.is_empty());
        assert_eq!(published.preserved, vec![conf_path.clone()]);
        assert_eq!(fs::read(&conf_path).unwrap(), conf_bytes);
        assert!(JournalTarget::Metadata.path(root.path()).is_file());
        assert!(JournalTarget::Launch.path(root.path()).is_file());
    }
}
