//! Workspace-locked `show`, `get`, `mutate`, `validate`, and mutation-binding operations for
//! Minecraft `server.properties`.
//!
//! Operates strictly on format-agnostic [`crate::local::managed::config_doc`] DTOs with zero
//! dependency on the TOML editor.

// Imports

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value as JsonValue;

use crate::local::{
    managed::{
        config_doc::{
            ChangeOp, ChangeRecord, ConfigMutateResult, ConfigMutation, FileValidation, FlatEntry,
            GetEntry, ShowDocument, ShowSection, ShowSectionEntry, ShowSectionKind, ValueType,
            ValueTypeHint,
        },
        journal::{self, WorkspaceLock},
    },
    mc::server::config as server_config,
};

use super::{
    codec::{
        Properties, decode_raw_bytes_lossy_latin1, inspect_single_property_lazy, parse_document,
        parse_ordered, remove_key, upsert_key,
    },
    rcon::{
        PortField, REDACTED_PLACEHOLDER, contains_secret_declaration, is_secret_key,
        properties_path_from_working_dir, redact_raw_file,
    },
};

/// Resolves `<workingDirectory>/server.properties` strictly inside `root` under a shared
/// [`WorkspaceLock`], consulting `launch.toml` when present.
pub fn resolve_properties_path(root: &Path) -> Result<PathBuf> {
    let lock = WorkspaceLock::acquire_read(root)?;
    resolve_properties_path_locked(root, &lock)
}

/// Resolves `<workingDirectory>/server.properties` strictly inside `root` while the caller holds
/// [`WorkspaceLock`].
pub fn resolve_properties_path_locked(root: &Path, lock: &WorkspaceLock) -> Result<PathBuf> {
    lock.ensure_held_for(root, "resolving server.properties path")?;
    let working_dir = server_config::read_working_directory(root)?;
    properties_path_from_working_dir(root, working_dir.as_deref())
}

/// Ordered mutation applied to `server.properties`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertiesMutation {
    Set { key: String, value: String },
    Unset { key: String },
}

/// Binds generic [`ConfigMutation`] commands into typed [`PropertiesMutation`] steps, enforcing
/// Java Properties string-only semantics (no explicit `--type`, no `+=`/`-=`, flat string/null
/// JSON Merge Patch objects).
pub fn bind_mutations(mutations: &[ConfigMutation]) -> Result<Vec<PropertiesMutation>> {
    let mut out = Vec::with_capacity(mutations.len());
    for mutation in mutations {
        match mutation {
            ConfigMutation::Set { expr, value_type } => {
                ensure!(
                    *value_type == ValueTypeHint::Auto,
                    "explicit --type is not supported for server.properties; all values are strings"
                );
                let Some((lhs, raw_value)) = expr.split_once('=') else {
                    bail!("invalid property assignment {expr:?}: expected KEY=VALUE");
                };
                if lhs.ends_with('+') || lhs.ends_with('-') {
                    bail!(
                        "list operators ('+=' / '-=') are not supported for server.properties in {expr:?}"
                    );
                }
                ensure!(
                    !lhs.is_empty(),
                    "property assignment {expr:?} is missing a key before '='"
                );
                validate_property_key(lhs)?;
                out.push(PropertiesMutation::Set {
                    key: lhs.to_owned(),
                    value: raw_value.to_owned(),
                });
            }
            ConfigMutation::Unset { key } => {
                validate_property_key(key)?;
                out.push(PropertiesMutation::Unset { key: key.clone() });
            }
            ConfigMutation::Patch { patch } => {
                let Some(map) = patch.as_object() else {
                    bail!(
                        "server.properties patch must be a flat JSON object of string or null values"
                    );
                };
                for (key, value) in map {
                    validate_property_key(key)?;
                    match value {
                        JsonValue::String(text) => out.push(PropertiesMutation::Set {
                            key: key.clone(),
                            value: text.clone(),
                        }),
                        JsonValue::Null => out.push(PropertiesMutation::Unset { key: key.clone() }),
                        other => bail!(
                            "server.properties patch value for {key:?} must be a string or null, found {}",
                            json_kind(other)
                        ),
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Reads and projects `server.properties` for `config show`, redacting non-empty secrets unless
/// `show_secrets` is enabled.
pub fn show_properties(
    root: &Path,
    raw_file: bool,
    show_secrets: bool,
) -> Result<(PathBuf, ShowDocument)> {
    let lock = WorkspaceLock::acquire_read(root)?;
    let path = resolve_properties_path_locked(root, &lock)?;
    let bytes = read_existing_properties_bytes(&path)?;
    let ordered = parse_ordered(&bytes)
        .with_context(|| format!("failed to parse server.properties at {path:?}"))?;

    let mut data_map = serde_json::Map::new();
    let mut section_entries = Vec::with_capacity(ordered.len());
    let mut flat_entries = Vec::with_capacity(ordered.len());
    let mut secrets_redacted = Vec::new();

    for (key, value) in ordered {
        let redact = !show_secrets && is_secret_key(&key) && !value.is_empty();
        if redact && !secrets_redacted.contains(&key) {
            secrets_redacted.push(key.clone());
        }
        let shown = if redact {
            REDACTED_PLACEHOLDER.to_owned()
        } else {
            value
        };
        let escaped_literal = if redact {
            REDACTED_PLACEHOLDER.to_owned()
        } else {
            serde_json::to_string(&shown).unwrap_or_else(|_| format!("{shown:?}"))
        };
        data_map.insert(key.clone(), JsonValue::String(shown.clone()));
        section_entries.push(ShowSectionEntry {
            key: key.clone(),
            display_key: key.clone(),
            value_type: ValueType::String,
            value: JsonValue::String(shown.clone()),
            formatted_value: escaped_literal,
            redacted: redact,
        });
        flat_entries.push(FlatEntry {
            key,
            value_type: ValueType::String,
            value: JsonValue::String(shown.clone()),
            tsv_value: shown,
            redacted: redact,
        });
    }

    let raw = if raw_file {
        if show_secrets {
            Some(decode_raw_bytes_lossy_latin1(&bytes))
        } else {
            let (redacted_raw, raw_secrets) = redact_raw_file(&bytes)?;
            for key in raw_secrets {
                if !secrets_redacted.contains(&key) {
                    secrets_redacted.push(key);
                }
            }
            Some(redacted_raw)
        }
    } else {
        None
    };

    let sections = if section_entries.is_empty() {
        Vec::new()
    } else {
        vec![ShowSection {
            kind: ShowSectionKind::Root,
            header: None,
            entries: section_entries,
        }]
    };

    Ok((
        path,
        ShowDocument {
            data: JsonValue::Object(data_map),
            sections,
            entries: flat_entries,
            raw,
            secrets_redacted,
        },
    ))
}

/// Lazily reads only the requested keys from `server.properties` so unrelated malformed lines
/// never block targeted queries. Explicit `get rcon.password` returns the real value.
pub fn get_properties(
    root: &Path,
    queries: &[String],
    default: Option<&str>,
) -> Result<(PathBuf, Vec<GetEntry>)> {
    ensure!(!queries.is_empty(), "at least one key is required");
    for key in queries {
        validate_property_key(key)?;
    }
    let lock = WorkspaceLock::acquire_read(root)?;
    let path = resolve_properties_path_locked(root, &lock)?;
    let key_refs: Vec<&str> = queries.iter().map(String::as_str).collect();
    let Some(properties) = Properties::read_selected(&path, &key_refs)? else {
        bail!("server.properties does not exist at {}", path.display());
    };
    let mut entries = Vec::with_capacity(queries.len());
    for key in queries {
        match properties.get(key)? {
            Some(value) => entries.push(GetEntry {
                query: key.clone(),
                key: key.clone(),
                value_type: ValueType::String,
                value: JsonValue::String(value),
                default_used: false,
            }),
            None => {
                if let Some(fallback) = default {
                    entries.push(GetEntry {
                        query: key.clone(),
                        key: key.clone(),
                        value_type: ValueType::String,
                        value: JsonValue::String(fallback.to_owned()),
                        default_used: true,
                    });
                } else {
                    bail!("key {key:?} is not set in {}", path.display());
                }
            }
        }
    }
    Ok((path, entries))
}

/// Applies ordered mutations to `server.properties` without pre-decoding unrelated lines,
/// ensuring broken keys can be repaired via `set` or `unset`. Atomically replaces the file
/// preserving permissions (or enforcing Unix `0o600` whenever the final document has a non-empty
/// `rcon.password`).
pub fn mutate_properties(
    root: &Path,
    mutations: &[PropertiesMutation],
    create: bool,
    dry_run: bool,
    show_secrets: bool,
) -> Result<ConfigMutateResult> {
    let lock = WorkspaceLock::acquire_for_edit(root, dry_run)?;
    let path = resolve_properties_path_locked(root, &lock)?;

    let existing = match fs::symlink_metadata(&path) {
        Ok(meta) => {
            ensure!(
                !meta.file_type().is_symlink() && meta.is_file(),
                "refusing to edit non-regular server.properties at {}",
                path.display()
            );
            Some(
                fs::read(&path)
                    .with_context(|| format!("failed to read server.properties at {path:?}"))?,
            )
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to inspect server.properties at {path:?}"));
        }
    };

    let created = existing.is_none();
    if created && !create {
        bail!(
            "server.properties does not exist at {}; pass --create to create it",
            path.display()
        );
    }

    let original = existing.clone();
    let mut current = existing;
    let mut changes = Vec::new();

    for mutation in mutations {
        match mutation {
            PropertiesMutation::Set { key, value } => {
                validate_property_key(key)?;
                let (before_decoded, had_key, decode_failed) =
                    inspect_single_property_lazy(current.as_deref(), key);
                if had_key && !decode_failed && before_decoded.as_deref() == Some(value.as_str()) {
                    continue;
                }
                let updated = upsert_key(current.as_deref(), key, value)?;
                current = Some(updated);

                let secret = !show_secrets && is_secret_key(key);
                let redact_before =
                    secret && before_decoded.as_deref().is_some_and(|v| !v.is_empty());
                let redact_after = secret && !value.is_empty();
                let redacted = redact_before || redact_after;
                let before_json = before_decoded.map(|val| {
                    if redact_before {
                        JsonValue::String(REDACTED_PLACEHOLDER.to_owned())
                    } else {
                        JsonValue::String(val)
                    }
                });
                let after_json = Some(if redact_after {
                    JsonValue::String(REDACTED_PLACEHOLDER.to_owned())
                } else {
                    JsonValue::String(value.clone())
                });
                changes.push(ChangeRecord {
                    key: key.clone(),
                    op: ChangeOp::Set,
                    before: before_json,
                    after: after_json,
                    redacted,
                });
            }
            PropertiesMutation::Unset { key } => {
                validate_property_key(key)?;
                let Some(bytes) = current.as_deref() else {
                    continue;
                };
                let (before_decoded, _, _) = inspect_single_property_lazy(Some(bytes), key);
                let (updated, removed) = remove_key(bytes, key)?;
                if !removed {
                    continue;
                }
                current = Some(updated);

                let secret = !show_secrets && is_secret_key(key);
                let redact_before =
                    secret && before_decoded.as_deref().is_some_and(|v| !v.is_empty());
                let before_json = before_decoded.map(|val| {
                    if redact_before {
                        JsonValue::String(REDACTED_PLACEHOLDER.to_owned())
                    } else {
                        JsonValue::String(val)
                    }
                });
                changes.push(ChangeRecord {
                    key: key.clone(),
                    op: ChangeOp::Unset,
                    before: before_json,
                    after: None,
                    redacted: redact_before,
                });
            }
        }
    }

    let final_bytes = current.unwrap_or_default();
    let changed = created || original.as_deref() != Some(final_bytes.as_slice());

    if !dry_run && changed {
        if created
            && let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create directory {parent:?}"))?;
        }
        let force_owner_only = contains_secret_declaration(&final_bytes)?;
        journal::atomic_replace_preserving_permissions(&path, &final_bytes, force_owner_only)?;
    }

    Ok(ConfigMutateResult {
        file: path,
        created,
        changed,
        changes,
        warnings: Vec::new(),
    })
}

/// Validates `server.properties` syntax, `server-port` (if present and non-empty), and enabled
/// RCON connection parameters under a shared [`WorkspaceLock`].
pub fn validate_properties(
    root: &Path,
    missing_is_ok: bool,
) -> Result<(Option<PathBuf>, FileValidation)> {
    let lock = WorkspaceLock::acquire_read(root)?;
    validate_properties_locked(root, &lock, missing_is_ok)
}

/// Validates `server.properties` while the caller holds [`WorkspaceLock`].
///
/// Returns `(None, FileValidation { exists: None, valid: false, .. })` when `launch.toml` prevents
/// resolving `server.properties`'s physical location.
pub fn validate_properties_locked(
    root: &Path,
    lock: &WorkspaceLock,
    missing_is_ok: bool,
) -> Result<(Option<PathBuf>, FileValidation)> {
    lock.ensure_held_for(root, "validating server.properties")?;
    let path = match resolve_properties_path_locked(root, lock) {
        Ok(path) => path,
        Err(error) => {
            return Ok((
                None,
                FileValidation {
                    exists: None,
                    valid: false,
                    errors: vec![format!("{error:#}")],
                },
            ));
        }
    };
    let bytes = match fs::symlink_metadata(&path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Ok((
                    Some(path.clone()),
                    FileValidation {
                        exists: Some(true),
                        valid: false,
                        errors: vec![format!(
                            "server.properties is not a regular file at {}",
                            path.display()
                        )],
                    },
                ));
            }
            match fs::read(&path)
                .with_context(|| format!("failed to read server.properties at {path:?}"))
            {
                Ok(bytes) => bytes,
                Err(error) => {
                    return Ok((
                        Some(path),
                        FileValidation {
                            exists: Some(true),
                            valid: false,
                            errors: vec![format!("{error:#}")],
                        },
                    ));
                }
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok((
                Some(path.clone()),
                FileValidation {
                    exists: Some(false),
                    valid: missing_is_ok,
                    errors: if missing_is_ok {
                        Vec::new()
                    } else {
                        vec![format!(
                            "server.properties does not exist at {}",
                            path.display()
                        )]
                    },
                },
            ));
        }
        Err(error) => {
            let err = anyhow::Error::new(error)
                .context(format!("failed to inspect server.properties at {path:?}"));
            return Ok((
                Some(path),
                FileValidation {
                    exists: None,
                    valid: false,
                    errors: vec![format!("{err:#}")],
                },
            ));
        }
    };

    let mut errors = Vec::new();
    match parse_document(&bytes) {
        Ok(properties) => {
            match properties.server_port() {
                Ok(PortField::Invalid { raw, error }) => {
                    errors.push(format!("invalid server-port {raw:?}: {error}"));
                }
                Ok(_) => {}
                Err(error) => errors.push(format!("{error:#}")),
            }
            if let Err(error) = properties.rcon().connection() {
                errors.push(format!("{error:#}"));
            }
        }
        Err(error) => errors.push(format!("{error:#}")),
    }

    Ok((
        Some(path),
        FileValidation {
            exists: Some(true),
            valid: errors.is_empty(),
            errors,
        },
    ))
}

fn validate_property_key(key: &str) -> Result<()> {
    ensure!(!key.is_empty(), "property key must not be empty");
    ensure!(
        !key.contains('\0'),
        "property key must not contain NUL bytes"
    );
    Ok(())
}

fn read_existing_properties_bytes(path: &Path) -> Result<Vec<u8>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(
                !meta.file_type().is_symlink() && meta.is_file(),
                "refusing to read non-regular server.properties at {}",
                path.display()
            );
            fs::read(path).with_context(|| format!("failed to read server.properties at {path:?}"))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            bail!("server.properties does not exist at {}", path.display());
        }
        Err(error) => {
            Err(error).with_context(|| format!("failed to inspect server.properties at {path:?}"))
        }
    }
}

fn json_kind(value: &JsonValue) -> &'static str {
    match value {
        JsonValue::Null => "null",
        JsonValue::Bool(_) => "boolean",
        JsonValue::Number(_) => "number",
        JsonValue::String(_) => "string",
        JsonValue::Array(_) => "array",
        JsonValue::Object(_) => "object",
    }
}
