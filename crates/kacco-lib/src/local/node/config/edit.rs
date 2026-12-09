//! Lossless read, query, mutation, and validation operations for Velocity `node.toml`.

use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::local::{
    managed::{
        config_doc::{ConfigMutateResult, ConfigMutation, FileValidation, GetEntry, ShowDocument},
        journal::{self, WorkspaceLock},
        process::RestartDefaultsConfig,
        toml_editor::{
            self,
            file::{parse_cst, read_existing_toml, validate_optional_toml},
        },
    },
    node::config::{decode_node_with_defaults, schema::node_schema},
};

pub use super::node_path;

/// Reads and projects `node.toml` for `config show`.
pub fn show_node(root: &Path, raw_file: bool) -> Result<(PathBuf, ShowDocument)> {
    let _lock = WorkspaceLock::acquire_read(root)?;
    let path = node_path(root);
    let text = read_existing_toml(&path, "node.toml")?;
    let doc = parse_cst(&text, &path)?;
    Ok((
        path,
        toml_editor::extract_show_document(&doc, raw_file.then_some(text)),
    ))
}

/// Queries one or more keys from `node.toml` with shortcut normalization.
pub fn get_node(
    root: &Path,
    queries: &[String],
    default: Option<&str>,
) -> Result<(PathBuf, Vec<GetEntry>)> {
    let _lock = WorkspaceLock::acquire_read(root)?;
    let path = node_path(root);
    let text = read_existing_toml(&path, "node.toml")?;
    let doc = parse_cst(&text, &path)?;
    let schema = node_schema();
    let entries = toml_editor::get_entries(&doc, queries, default, Some(&schema))?;
    Ok((path, entries))
}

/// Applies ordered mutations to `node.toml`, validates through `decode_node_with_defaults`,
/// and atomically persists preserving file permissions.
pub fn mutate_node(
    root: &Path,
    mutations: &[ConfigMutation],
    dry_run: bool,
    restart_defaults: &RestartDefaultsConfig,
) -> Result<ConfigMutateResult> {
    let _lock = WorkspaceLock::acquire_for_edit(root, dry_run)?;
    let path = node_path(root);
    let original = read_existing_toml(&path, "node.toml")?;
    let mut doc = parse_cst(&original, &path)?;
    let schema = node_schema();

    let changes = toml_editor::apply_mutations(&mut doc, mutations, Some(&schema))?;
    let rendered = doc.to_string();
    let _ = decode_node_with_defaults(&rendered, restart_defaults)?;

    let changed = !changes.is_empty() && rendered != original;
    if !dry_run && changed {
        journal::atomic_replace_preserving_permissions(&path, rendered.as_bytes(), false)?;
    }

    Ok(ConfigMutateResult {
        file: path,
        created: false,
        changed,
        changes,
        warnings: Vec::new(),
    })
}

/// Validates `node.toml` using Host-configured auto-restart defaults under a shared
/// [`WorkspaceLock`].
pub fn validate_node(
    root: &Path,
    restart_defaults: &RestartDefaultsConfig,
) -> Result<(PathBuf, FileValidation)> {
    let lock = WorkspaceLock::acquire_read(root)?;
    validate_node_locked(root, &lock, restart_defaults)
}

/// Validates `node.toml` using Host-configured auto-restart defaults while the caller holds
/// [`WorkspaceLock`].
pub fn validate_node_locked(
    root: &Path,
    lock: &WorkspaceLock,
    restart_defaults: &RestartDefaultsConfig,
) -> Result<(PathBuf, FileValidation)> {
    lock.ensure_held_for(root, "validating node.toml")?;
    let path = node_path(root);
    let validation = validate_optional_toml(&path, "node.toml", false, |text| {
        match decode_node_with_defaults(text, restart_defaults) {
            Ok(_) => Vec::new(),
            Err(error) => vec![format!("{error:#}")],
        }
    });
    Ok((path, validation))
}
