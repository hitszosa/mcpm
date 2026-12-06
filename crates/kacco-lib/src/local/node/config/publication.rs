//! 2-file atomic journaled publication (`<meta_dir>/node.json` and `node.toml`) backed by
//! [`crate::local::managed::journal`].

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use super::decode_node;
use crate::local::{
    managed::journal::{self, JournalChange, JournalTarget},
    node::{NodeMetadata, NodeWorkspace, metadata},
};

pub use crate::local::managed::journal::{
    PendingPublication, PublicationRecoveryError, WorkspaceLock, recover_if_pending,
};

/// Transactional 2-file publication plan for `<meta_dir>/node.json` and optional `node.toml`.
pub struct NodePublication<'a> {
    pub identity: &'a NodeMetadata,
    pub config: NodeConfigAction<'a>,
    pub replace_existing: bool,
    pub recover_pending: bool,
}

/// Target transition for `node.toml` within a [`NodePublication`].
pub enum NodeConfigAction<'a> {
    Keep,
    Write(&'a str),
}

/// Actual filesystem outcome of a committed [`NodePublication`].
#[derive(Debug)]
pub struct PublishedNode {
    pub node: NodeWorkspace,
    pub created: Vec<PathBuf>,
    pub replaced: Vec<PathBuf>,
    pub preserved: Vec<PathBuf>,
    pub removed: Vec<PathBuf>,
    pub entry_configured: bool,
}

/// Atomically publishes `<meta_dir>/node.json` together with the optional `node.toml` transition
/// while the caller holds an exclusive [`WorkspaceLock`].
///
/// Uses the shared v1 recovery journal (`<meta_dir>/launch-publication.json`) with rollback on
/// partial write failure.
pub fn commit(
    root: &Path,
    lock: &WorkspaceLock,
    plan: NodePublication<'_>,
) -> Result<PublishedNode> {
    ensure!(
        root.is_dir(),
        "node root is not an existing directory: {root:?}"
    );
    lock.ensure_write_for(root, "node configuration publication")?;
    let (identity, metadata_bytes) = metadata::encode(root, plan.identity)?;
    if let NodeConfigAction::Write(text) = plan.config {
        decode_node(text)?;
    }
    let node = NodeWorkspace::registration_snapshot(root.to_owned(), identity)?;
    if plan.recover_pending {
        recover_if_pending(root, lock).context(
            "failed to recover interrupted configuration publication; no files were modified",
        )?;
    } else {
        WorkspaceLock::require_clean(root)?;
    }
    let old_metadata = journal::existing(&JournalTarget::NodeMetadata.path(root))?;
    let (old_config, config_conflict, preserved_config) = match plan.config {
        NodeConfigAction::Keep => (
            None,
            false,
            journal::path_exists(&JournalTarget::NodeConfig.path(root))?,
        ),
        NodeConfigAction::Write(_) => {
            let old = journal::existing(&JournalTarget::NodeConfig.path(root))?;
            let exists = old.is_some();
            (old, exists, false)
        }
    };
    ensure!(
        plan.replace_existing || (old_metadata.is_none() && !config_conflict),
        "node registration or node.toml already exists; replace explicitly to overwrite"
    );
    let mut files = vec![JournalChange {
        target: JournalTarget::NodeMetadata,
        before: old_metadata,
        after: Some(metadata_bytes),
    }];
    if let NodeConfigAction::Write(text) = plan.config {
        files.push(JournalChange {
            target: JournalTarget::NodeConfig,
            before: old_config,
            after: Some(text.as_bytes().to_vec()),
        });
    }
    let committed = journal::commit_journal(root, lock, files)?;
    let mut result = PublishedNode {
        node,
        created: Vec::new(),
        replaced: Vec::new(),
        preserved: Vec::new(),
        removed: Vec::new(),
        entry_configured: matches!(plan.config, NodeConfigAction::Write(_)),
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
    if preserved_config {
        result.preserved.push(JournalTarget::NodeConfig.path(root));
    }
    Ok(result)
}
