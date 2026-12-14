//! Lossless read, query, mutation, cluster-route guard, and validation operations for Velocity
//! `velocity.toml`.
//!
//! Respects minimal responsibility (never hardcodes Velocity's full upstream schema and never
//! reads `forwarding.secret`) while preventing accidental clobbering of `[cluster]`-managed
//! `[servers]` routes and `servers.try` unless `--force` is explicitly provided.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};

use crate::local::{
    managed::{
        config_doc::{ConfigMutateResult, ConfigMutation, FileValidation, GetEntry, ShowDocument},
        journal::{self, WorkspaceLock},
        process::RestartDefaultsConfig,
        toml_editor::{
            self,
            file::{parse_cst, read_existing_toml, read_optional_toml, validate_optional_toml},
        },
    },
    node::{
        config::{self as node_config, NodeConfig},
        velocity_toml::{
            parse_bind_port,
            sync::{extract_default_velocity_toml, read_cluster_routes},
            velocity_toml_path_from_node,
        },
    },
};

/// Resolves `<working_dir>/velocity.toml` strictly inside `root` under a shared [`WorkspaceLock`],
/// consulting `node.toml`'s `process.workingDirectory` when `node.toml` exists.
pub fn resolve_velocity_path(root: &Path) -> Result<PathBuf> {
    let lock = WorkspaceLock::acquire_read(root)?;
    resolve_velocity_path_locked(root, &lock)
}

/// Resolves `<working_dir>/velocity.toml` strictly inside `root` while the caller holds
/// [`WorkspaceLock`].
pub fn resolve_velocity_path_locked(root: &Path, lock: &WorkspaceLock) -> Result<PathBuf> {
    lock.ensure_held_for(root, "resolving velocity.toml path")?;
    let working_dir = node_config::read_working_directory(root)?;
    velocity_toml_path_from_node(root, working_dir.as_deref())
}

/// Reads and projects `velocity.toml` for `config show`, returning its resolved path and document.
pub fn show_velocity(root: &Path, raw_file: bool) -> Result<(PathBuf, ShowDocument)> {
    let lock = WorkspaceLock::acquire_read(root)?;
    let path = resolve_velocity_path_locked(root, &lock)?;
    let text = read_existing_toml(&path, "velocity.toml")?;
    let doc = parse_cst(&text, &path)?;
    Ok((
        path,
        toml_editor::extract_show_document(&doc, raw_file.then_some(text)),
    ))
}

/// Queries one or more keys from `velocity.toml`, returning its resolved path and query results.
pub fn get_velocity(
    root: &Path,
    queries: &[String],
    default: Option<&str>,
) -> Result<(PathBuf, Vec<GetEntry>)> {
    let lock = WorkspaceLock::acquire_read(root)?;
    let path = resolve_velocity_path_locked(root, &lock)?;
    let text = read_existing_toml(&path, "velocity.toml")?;
    let doc = parse_cst(&text, &path)?;
    let entries = toml_editor::get_entries(&doc, queries, default, None)?;
    Ok((path, entries))
}

/// Applies ordered mutations to `velocity.toml` with 3-layer dynamic type binding, cluster route
/// protection (unless `force` is true), optional `--create` extraction from the configured
/// Velocity JAR, validation, and permission-preserving atomic persistence.
pub fn mutate_velocity(
    root: &Path,
    mutations: &[ConfigMutation],
    create: bool,
    force: bool,
    dry_run: bool,
    restart_defaults: &RestartDefaultsConfig,
) -> Result<ConfigMutateResult> {
    let _lock = WorkspaceLock::acquire_for_edit(root, dry_run)?;

    let node_cfg = node_config::read_optional_node_with_defaults(root, restart_defaults)?;
    let working_dir_rel = node_cfg
        .as_ref()
        .and_then(|cfg| cfg.process.working_directory.as_deref());
    let path = velocity_toml_path_from_node(root, working_dir_rel)?;

    let warnings = check_cluster_route_guard(root, node_cfg.as_ref(), mutations, force)?;

    let existing = read_optional_toml(&path, "velocity.toml")?;
    let created = existing.is_none();
    let (original, mut doc) = match existing {
        Some(text) => {
            let doc = parse_cst(&text, &path)?;
            (Some(text), doc)
        }
        None => {
            ensure!(
                create,
                "velocity.toml does not exist at {}; pass --create to initialize it from the configured Velocity JAR",
                path.display()
            );
            let Some(cfg) = node_cfg.as_ref() else {
                bail!(
                    "cannot initialize missing velocity.toml: node.toml is missing at {}",
                    node_config::node_path(root).display()
                );
            };
            let working_dir = path.parent().unwrap_or(root);
            let doc = extract_default_velocity_toml(working_dir, &cfg.entry)?;
            (None, doc)
        }
    };

    let changes = toml_editor::apply_mutations(&mut doc, mutations, None)?;
    let rendered = doc.to_string();
    validate_velocity_text(&rendered, &path)?;

    let changed = created || (!changes.is_empty() && original.as_deref() != Some(rendered.as_str()));
    if !dry_run && changed {
        if created
            && let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create directory {parent:?}"))?;
        }
        journal::atomic_replace_preserving_permissions(&path, rendered.as_bytes(), false)?;
    }

    Ok(ConfigMutateResult {
        file: path,
        created,
        changed,
        changes,
        warnings,
    })
}

/// Validates `velocity.toml` TOML syntax, `bind` port syntax (when present), and `[servers]` /
/// `[servers].try` structure under a shared [`WorkspaceLock`].
pub fn validate_velocity(
    root: &Path,
    missing_is_ok: bool,
) -> Result<(Option<PathBuf>, FileValidation)> {
    let lock = WorkspaceLock::acquire_read(root)?;
    validate_velocity_locked(root, &lock, missing_is_ok)
}

/// Validates `velocity.toml` while the caller holds [`WorkspaceLock`].
///
/// Returns `(None, FileValidation { exists: None, valid: false, .. })` when `node.toml` prevents
/// resolving `velocity.toml`'s physical location.
pub fn validate_velocity_locked(
    root: &Path,
    lock: &WorkspaceLock,
    missing_is_ok: bool,
) -> Result<(Option<PathBuf>, FileValidation)> {
    lock.ensure_held_for(root, "validating velocity.toml")?;
    let path = match resolve_velocity_path_locked(root, lock) {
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
    let validation = validate_optional_toml(&path, "velocity.toml", missing_is_ok, |text| {
        match validate_velocity_text(text, &path) {
            Ok(()) => Vec::new(),
            Err(error) => vec![format!("{error:#}")],
        }
    });
    Ok((Some(path), validation))
}

fn check_cluster_route_guard(
    root: &Path,
    node_cfg: Option<&NodeConfig>,
    mutations: &[ConfigMutation],
    force: bool,
) -> Result<Vec<String>> {
    let ledger = read_cluster_routes(root)?;
    let mut managed_by_lower: BTreeMap<String, String> = ledger
        .managed_keys
        .into_iter()
        .map(|route| (route.to_ascii_lowercase(), route))
        .collect();
    let mut manages_try = false;

    if let Some(cluster) = node_cfg.and_then(|cfg| cfg.cluster.as_ref()) {
        for route in cluster.servers.keys() {
            managed_by_lower
                .entry(route.to_ascii_lowercase())
                .or_insert_with(|| route.clone());
        }
        manages_try = cluster.try_order.is_some();
    }

    if managed_by_lower.is_empty() && !manages_try {
        return Ok(Vec::new());
    }

    let touched_paths = toml_editor::collect_mutation_paths(mutations, None)?;
    let mut guarded_reasons = Vec::new();
    let mut seen_reasons = BTreeSet::new();

    for segments in touched_paths {
        let reason = match segments.as_slice() {
            [first] if first == "servers" => {
                Some("table `servers` contains entries managed by [cluster] in node.toml".to_owned())
            }
            [first, second, ..] if first == "servers" => {
                if second.eq_ignore_ascii_case("try") {
                    manages_try.then(|| {
                        "key `servers.try` is managed by `cluster.try` in node.toml".to_owned()
                    })
                } else {
                    managed_by_lower
                        .get(&second.to_ascii_lowercase())
                        .map(|managed| {
                            format!(
                                "key `servers.{second}` matches cluster-managed route {managed:?} in node.toml"
                            )
                        })
                }
            }
            _ => None,
        };
        if let Some(reason) = reason
            && seen_reasons.insert(reason.clone())
        {
            guarded_reasons.push(reason);
        }
    }

    if guarded_reasons.is_empty() {
        return Ok(Vec::new());
    }

    if !force {
        bail!(
            "refusing to modify cluster-managed velocity.toml entries ({}); edit node.toml instead or pass --force to override temporarily",
            guarded_reasons.join("; ")
        );
    }

    Ok(guarded_reasons
        .into_iter()
        .map(|reason| {
            format!("{reason}; manual changes will be overwritten on the next cluster launch or reload")
        })
        .collect())
}

fn validate_velocity_text(text: &str, path: &Path) -> Result<()> {
    let table: toml::Table =
        toml::from_str(text).with_context(|| format!("invalid TOML in velocity.toml at {path:?}"))?;
    if let Some(bind) = table.get("bind") {
        let Some(bind_str) = bind.as_str() else {
            bail!("velocity.toml `bind` must be a string");
        };
        ensure!(
            parse_bind_port(bind_str).is_some(),
            "velocity.toml `bind` ({bind_str:?}) must specify a valid host:port with port in 1..=65535"
        );
    }
    if let Some(servers) = table.get("servers") {
        let Some(servers_table) = servers.as_table() else {
            bail!("velocity.toml `[servers]` must be a TOML table");
        };
        if let Some(try_val) = servers_table.get("try") {
            let Some(arr) = try_val.as_array() else {
                bail!("velocity.toml `[servers].try` must be an array of strings");
            };
            ensure!(
                arr.iter().all(toml::Value::is_str),
                "velocity.toml `[servers].try` must contain only strings"
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use serde_json::json;
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

    use super::*;
    use crate::local::managed::config_doc::ValueTypeHint;

    fn write_velocity_jar(path: &Path) {
        let file = fs::File::create(path).unwrap();
        let mut zip = ZipWriter::new(file);
        zip.start_file("default-velocity.toml", SimpleFileOptions::default().compression_method(CompressionMethod::Stored))
            .unwrap();
        zip.write_all(
            br#"config-version = "2.7"
bind = "0.0.0.0:25565"
online-mode = true

[servers]
lobby = "127.0.0.1:30066"
try = ["lobby"]

[forced-hosts]
"lobby.example.com" = ["lobby"]
"#,
        )
        .unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn cluster_route_guard_force_create_and_symlink_escape() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write_velocity_jar(&root.join("velocity.jar"));

        fs::write(
            root.join("node.toml"),
            r#"version = 1

[entry]
type = "jar"
path = "velocity.jar"

[cluster]
try = ["lobby"]

[cluster.servers.lobby]
path = "../lobby"
port = "inherit"
"#,
        )
        .unwrap();

        let defaults = RestartDefaultsConfig::default();

        // Missing velocity.toml fails without --create.
        assert!(
            mutate_velocity(
                root,
                &[ConfigMutation::Set {
                    expr: "online-mode=false".into(),
                    value_type: ValueTypeHint::Auto,
                }],
                false,
                false,
                false,
                &defaults,
            )
            .is_err()
        );

        // --create initializes from JAR default-velocity.toml and applies mutation.
        let created = mutate_velocity(
            root,
            &[ConfigMutation::Set {
                expr: "online-mode=false".into(),
                value_type: ValueTypeHint::Auto,
            }],
            true,
            false,
            false,
            &defaults,
        )
        .unwrap();
        assert!(created.created);
        assert!(created.changed);
        assert!(root.join("velocity.toml").exists());

        // Case-insensitive guard blocks `servers.LOBBY` and `servers.try`.
        assert!(
            mutate_velocity(
                root,
                &[ConfigMutation::Set {
                    expr: "servers.LOBBY=127.0.0.1:9999".into(),
                    value_type: ValueTypeHint::Auto,
                }],
                false,
                false,
                false,
                &defaults,
            )
            .is_err()
        );
        assert!(
            mutate_velocity(
                root,
                &[ConfigMutation::Set {
                    expr: "servers.try=[\"other\"]".into(),
                    value_type: ValueTypeHint::Auto,
                }],
                false,
                false,
                false,
                &defaults,
            )
            .is_err()
        );

        // Unmanaged route via patch is allowed without --force.
        let unmanaged = mutate_velocity(
            root,
            &[ConfigMutation::Patch {
                patch: json!({ "servers": { "custom": "127.0.0.1:25599" } }),
            }],
            false,
            false,
            false,
            &defaults,
        )
        .unwrap();
        assert!(unmanaged.warnings.is_empty());

        // --force allows guarded route and emits warning.
        let forced = mutate_velocity(
            root,
            &[ConfigMutation::Set {
                expr: "servers.LOBBY=127.0.0.1:9999".into(),
                value_type: ValueTypeHint::Auto,
            }],
            false,
            true,
            false,
            &defaults,
        )
        .unwrap();
        assert!(!forced.warnings.is_empty());

        // Symlink escape in workingDirectory is rejected.
        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink(outside.path(), root.join("escape")).unwrap();
            assert!(velocity_toml_path_from_node(root, Some("escape")).is_err());
        }
    }
}
