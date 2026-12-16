//! Lossless read, query, mutation, and validation operations for Minecraft Server
//! `conf.toml` and `launch.toml`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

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
    mc::server::config::{
        decode_conf_with_defaults, decode_launch,
        schema::{conf_schema, launch_schema},
        validate_pair,
    },
};

pub use super::{conf_path, launch_path};

/// Reads and projects `conf.toml` for `config show`.
pub fn show_conf(root: &Path, raw_file: bool) -> Result<(PathBuf, ShowDocument)> {
    let _lock = WorkspaceLock::acquire_read(root)?;
    let path = conf_path(root);
    let text = read_existing_toml(&path, "conf.toml")?;
    let doc = parse_cst(&text, &path)?;
    Ok((
        path,
        toml_editor::extract_show_document(&doc, raw_file.then_some(text)),
    ))
}

/// Reads and projects `launch.toml` for `config show`.
pub fn show_launch(root: &Path, raw_file: bool) -> Result<(PathBuf, ShowDocument)> {
    let _lock = WorkspaceLock::acquire_read(root)?;
    let path = launch_path(root);
    let text = read_existing_toml(&path, "launch.toml")?;
    let doc = parse_cst(&text, &path)?;
    Ok((
        path,
        toml_editor::extract_show_document(&doc, raw_file.then_some(text)),
    ))
}

/// Queries one or more keys from `conf.toml` with shortcut normalization.
pub fn get_conf(
    root: &Path,
    queries: &[String],
    default: Option<&str>,
) -> Result<(PathBuf, Vec<GetEntry>)> {
    let _lock = WorkspaceLock::acquire_read(root)?;
    let path = conf_path(root);
    let text = read_existing_toml(&path, "conf.toml")?;
    let doc = parse_cst(&text, &path)?;
    let schema = conf_schema();
    let entries = toml_editor::get_entries(&doc, queries, default, Some(&schema))?;
    Ok((path, entries))
}

/// Queries one or more keys from `launch.toml`.
pub fn get_launch(
    root: &Path,
    queries: &[String],
    default: Option<&str>,
) -> Result<(PathBuf, Vec<GetEntry>)> {
    let _lock = WorkspaceLock::acquire_read(root)?;
    let path = launch_path(root);
    let text = read_existing_toml(&path, "launch.toml")?;
    let doc = parse_cst(&text, &path)?;
    let schema = launch_schema();
    let entries = toml_editor::get_entries(&doc, queries, default, Some(&schema))?;
    Ok((path, entries))
}

/// Applies ordered mutations to `conf.toml`, validates through `decode_conf_with_defaults` and
/// `validate_pair` (when `launch.toml` exists), and atomically persists preserving permissions.
pub fn mutate_conf(
    root: &Path,
    mutations: &[ConfigMutation],
    dry_run: bool,
    restart_defaults: &RestartDefaultsConfig,
) -> Result<ConfigMutateResult> {
    let _lock = WorkspaceLock::acquire_for_edit(root, dry_run)?;
    let path = conf_path(root);
    let original = read_existing_toml(&path, "conf.toml")?;
    let mut doc = parse_cst(&original, &path)?;
    let schema = conf_schema();

    let changes = toml_editor::apply_mutations(&mut doc, mutations, Some(&schema))?;
    let rendered = doc.to_string();
    let conf = decode_conf_with_defaults(&rendered, restart_defaults)?;

    if let Some(launch_text) = read_optional_toml(&launch_path(root), "launch.toml")? {
        let launch = decode_launch(&launch_text)?;
        validate_pair(&launch, &conf)
            .context("conf.toml conflicts with launch.toml; no files were modified")?;
    }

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

/// Applies ordered mutations to `launch.toml`, validates through `decode_launch` and
/// `validate_pair` (when `conf.toml` exists), and atomically persists preserving permissions.
pub fn mutate_launch(
    root: &Path,
    mutations: &[ConfigMutation],
    dry_run: bool,
    restart_defaults: &RestartDefaultsConfig,
) -> Result<ConfigMutateResult> {
    let _lock = WorkspaceLock::acquire_for_edit(root, dry_run)?;
    let path = launch_path(root);
    let original = read_existing_toml(&path, "launch.toml")?;
    let mut doc = parse_cst(&original, &path)?;
    let schema = launch_schema();

    let changes = toml_editor::apply_mutations(&mut doc, mutations, Some(&schema))?;
    let rendered = doc.to_string();
    let launch = decode_launch(&rendered)?;

    if let Some(conf_text) = read_optional_toml(&conf_path(root), "conf.toml")? {
        let conf = decode_conf_with_defaults(&conf_text, restart_defaults)?;
        validate_pair(&launch, &conf)
            .context("launch.toml conflicts with conf.toml; no files were modified")?;
    }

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

/// Validates `conf.toml` (and cross-file pair invariants when `launch.toml` is also valid)
/// under a shared [`WorkspaceLock`].
pub fn validate_conf(
    root: &Path,
    restart_defaults: &RestartDefaultsConfig,
) -> Result<(PathBuf, FileValidation)> {
    let lock = WorkspaceLock::acquire_read(root)?;
    validate_conf_locked(root, &lock, restart_defaults)
}

/// Validates `conf.toml` (and cross-file pair invariants when `launch.toml` is also valid)
/// while the caller holds [`WorkspaceLock`].
pub fn validate_conf_locked(
    root: &Path,
    lock: &WorkspaceLock,
    restart_defaults: &RestartDefaultsConfig,
) -> Result<(PathBuf, FileValidation)> {
    lock.ensure_held_for(root, "validating conf.toml")?;
    let path = conf_path(root);
    let validation = validate_optional_toml(&path, "conf.toml", false, |text| {
        let mut errors = Vec::new();
        match decode_conf_with_defaults(text, restart_defaults) {
            Ok(conf) => {
                if let Ok(Some(launch_text)) = read_optional_toml(&launch_path(root), "launch.toml")
                    && let Ok(launch) = decode_launch(&launch_text)
                    && let Err(error) = validate_pair(&launch, &conf)
                {
                    errors.push(format!("{error:#}"));
                }
            }
            Err(error) => errors.push(format!("{error:#}")),
        }
        errors
    });
    Ok((path, validation))
}

/// Validates `launch.toml` (and cross-file pair invariants when `conf.toml` is also valid)
/// under a shared [`WorkspaceLock`].
pub fn validate_launch(
    root: &Path,
    restart_defaults: &RestartDefaultsConfig,
) -> Result<(PathBuf, FileValidation)> {
    let lock = WorkspaceLock::acquire_read(root)?;
    validate_launch_locked(root, &lock, restart_defaults)
}

/// Validates `launch.toml` (and cross-file pair invariants when `conf.toml` is also valid)
/// while the caller holds [`WorkspaceLock`].
pub fn validate_launch_locked(
    root: &Path,
    lock: &WorkspaceLock,
    restart_defaults: &RestartDefaultsConfig,
) -> Result<(PathBuf, FileValidation)> {
    lock.ensure_held_for(root, "validating launch.toml")?;
    let path = launch_path(root);
    let validation = validate_optional_toml(&path, "launch.toml", false, |text| {
        let mut errors = Vec::new();
        match decode_launch(text) {
            Ok(launch) => {
                if let Ok(Some(conf_text)) = read_optional_toml(&conf_path(root), "conf.toml")
                    && let Ok(conf) = decode_conf_with_defaults(&conf_text, restart_defaults)
                    && let Err(error) = validate_pair(&launch, &conf)
                {
                    errors.push(format!("{error:#}"));
                }
            }
            Err(error) => errors.push(format!("{error:#}")),
        }
        errors
    });
    Ok((path, validation))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::local::managed::config_doc::ValueTypeHint;

    #[test]
    fn validate_pair_conflict_leaves_disk_untouched_and_preserves_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        let launch_text = r#"version = 1

[jvm]
extraArguments = ["-Dauthlibinjector.noLogFile"]

[entry]
type = "jar"
path = "server.jar"
"#;
        let conf_text = r#"version = 1

[java]

[server]
port = 25565
"#;
        fs::write(root.join("launch.toml"), launch_text).unwrap();
        let conf_file = root.join("conf.toml");
        fs::write(&conf_file, conf_text).unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&conf_file, fs::Permissions::from_mode(0o644)).unwrap();
        }

        // Cross-file conflict: authlib-injector.noLogFile duplicates launch.toml raw JVM property.
        let conflict = mutate_conf(
            root,
            &[
                ConfigMutation::Set {
                    expr: "authlib-injector.apiUrl=https://auth.example.com".into(),
                    value_type: ValueTypeHint::Auto,
                },
                ConfigMutation::Set {
                    expr: "authlib-injector.noLogFile=true".into(),
                    value_type: ValueTypeHint::Auto,
                },
            ],
            false,
            &RestartDefaultsConfig::default(),
        );
        let conflict_err = conflict.expect_err("duplicate authlib-injector property must fail");
        let conflict_msg = format!("{conflict_err:#}");
        assert!(
            conflict_msg.contains("conflicts with launch.toml")
                && conflict_msg.contains("authlib-injector.noLogFile"),
            "unexpected conflict error: {conflict_msg}"
        );
        assert_eq!(fs::read_to_string(&conf_file).unwrap(), conf_text);

        // Valid edit using shortcut `port` preserves 0o644 permissions.
        let outcome = mutate_conf(
            root,
            &[ConfigMutation::Set {
                expr: "port=25570".into(),
                value_type: ValueTypeHint::Auto,
            }],
            false,
            &RestartDefaultsConfig::default(),
        )
        .unwrap();
        assert!(outcome.changed);
        assert_eq!(outcome.changes[0].key, "server.port");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&conf_file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o644);
        }
    }
}
