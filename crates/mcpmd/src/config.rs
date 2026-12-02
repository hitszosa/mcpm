//! Configuration discovery for `mcpmd` entrypoints (`serve` and `link`).
//!
//! `mcpm-backend` and `mcpm-exec` never read `~/.mcpm/` on their own; `mcpmd` resolves
//! `MCPM_CONFIG_DIR` (or `~/.mcpm`) at process startup and hands decoded config objects down.

use std::{env, fs, io, path::PathBuf};

use anyhow::{Context, Result};
use mcpm_backend::config::BackendConfig;
use mcpm_exec::service::LinkConfig;

/// Resolves the root mcpm configuration directory (`$MCPM_CONFIG_DIR` or `~/.mcpm`).
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = env::var_os("MCPM_CONFIG_DIR")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    dirs::home_dir().map(|home| home.join(".mcpm"))
}

/// Loads Host `backend/*.toml` for `mcpmd serve`. Missing files fall back to defaults.
pub fn load_backend_config() -> Result<BackendConfig> {
    let Some(dir) = config_dir().map(|root| root.join("backend")) else {
        return Ok(BackendConfig::default());
    };
    BackendConfig::load_dir(&dir)
}

/// Loads [`LinkConfig`] from an explicit `--link-config` JSON payload (when spawned by `mcpm-exec`)
/// or from `<config_dir>/frontend/link.toml` (when `mcpmd link` is invoked directly).
pub fn load_link_config(override_json: Option<&str>) -> Result<LinkConfig> {
    if let Some(json) = override_json {
        let config: LinkConfig =
            serde_json::from_str(json).context("invalid --link-config JSON payload")?;
        config.validate()?;
        return Ok(config);
    }
    let Some(path) = config_dir().map(|root| root.join("frontend").join("link.toml")) else {
        return Ok(LinkConfig::default());
    };
    match fs::read_to_string(&path) {
        Ok(text) => LinkConfig::from_toml_str(&text)
            .with_context(|| format!("failed to parse link configuration {path:?}")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(LinkConfig::default()),
        Err(error) => Err(error).with_context(|| format!("failed to read {path:?}")),
    }
}
