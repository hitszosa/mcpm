//! Configuration discovery for `kaccod` entrypoints (`serve` and `link`).
//!
//! `kacco` and `kacco-exec` never read user config directories on their own; `kaccod` resolves
//! `~/.<app_name>/` (defaulting to `~/.kacco/`) at process startup and hands decoded config
//! objects down.

use std::{fs, io, path::PathBuf};

use anyhow::{Context, Result};
use kacco::config::{AppLayout, BackendConfig};
use kacco_exec::service::LinkConfig;

/// Resolves `~/.<app_name>` (defaulting to `~/.kacco`) for standalone `kaccod` invocations.
pub fn config_dir(app_name: Option<&str>) -> Result<Option<PathBuf>> {
    let layout = match app_name {
        Some(name) => AppLayout::from_app_name(name)?,
        None => AppLayout::default(),
    };
    Ok(dirs::home_dir().map(|home| layout.meta_dir(&home)))
}

/// Loads Host `backend/*.toml` for `kaccod serve`. Missing files fall back to defaults.
pub fn load_backend_config(app_name: Option<&str>) -> Result<BackendConfig> {
    let Some(dir) = config_dir(app_name)?.map(|root| root.join("backend")) else {
        return Ok(BackendConfig::default());
    };
    BackendConfig::load_dir(&dir)
}

/// Loads [`LinkConfig`] from an explicit `--link-config` JSON payload (when spawned by `kacco-exec`)
/// or from `<config_dir>/frontend/link.toml` (when `kaccod link` is invoked directly).
pub fn load_link_config(override_json: Option<&str>, app_name: Option<&str>) -> Result<LinkConfig> {
    if let Some(json) = override_json {
        let config: LinkConfig =
            serde_json::from_str(json).context("invalid --link-config JSON payload")?;
        config.validate()?;
        return Ok(config);
    }
    let Some(path) = config_dir(app_name)?.map(|root| root.join("frontend").join("link.toml"))
    else {
        return Ok(LinkConfig::default());
    };
    match fs::read_to_string(&path) {
        Ok(text) => LinkConfig::from_toml_str(&text)
            .with_context(|| format!("failed to parse link configuration {path:?}")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(LinkConfig::default()),
        Err(error) => Err(error).with_context(|| format!("failed to read {path:?}")),
    }
}
