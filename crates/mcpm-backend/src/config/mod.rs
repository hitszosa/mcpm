//! Host execution configuration (`backend/*.toml`) and caller-injected runtime context.
//!
//! `mcpm-backend` never proactively reads `~/.mcpm/backend/`; callers (`mcpm` locally, `mcpmd`
//! remotely, tests, or other frontends) construct [`BackendConfig`] explicitly via
//! [`BackendConfig::from_toml_files`], [`BackendConfig::load_dir`], or [`Default`] and install it
//! via [`init`] or [`scope`].

use std::{fs, io, path::Path};

use anyhow::{Context, Result};
use mcpm_lib::{
    download::{DownloadConfig, DownloadOptions, DownloadPolicyConfig, sources::MirrorsConfig},
    local::{cache::CacheConfig, runtime::RuntimeEnvironment},
    source::SourcesHttpConfig,
};
use serde::{Deserialize, Serialize};

mod context;
pub use context::{current, init, scope};
mod runtime;
pub use runtime::{
    DEFAULT_PARALLELISM, RuntimeConfig, RuntimeExecutionConfig, RuntimeLoggingConfig,
};
mod server;
pub use server::{ServerBackendConfig, ServerDefaultsConfig};
mod shim;
pub(crate) use shim::{
    DEFAULT_EVENTS_MAX_BYTES, DEFAULT_EVENTS_MAX_ITEMS, DEFAULT_HISTORY_MAX_BYTES,
    DEFAULT_HISTORY_MAX_RESPONSES, DEFAULT_PIPE_DRAIN_TIMEOUT,
};
pub use shim::{ShimConfig, ShimLimitsConfig, ShimRuntimeConfig, ShimTimeoutsConfig};

/// Complete Host-side backend configuration assembled from modular `backend/*.toml` files.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BackendConfig {
    pub runtime: RuntimeConfig,
    pub cache: CacheConfig,
    pub download: DownloadPolicyConfig,
    pub mirrors: MirrorsConfig,
    pub sources: SourcesHttpConfig,
    pub server: ServerBackendConfig,
    pub shim: ShimConfig,
}

/// Optional TOML document contents for each file in a `backend/` directory.
#[derive(Debug, Default, Clone, Copy)]
pub struct BackendTomlFiles<'a> {
    pub runtime: Option<&'a str>,
    pub cache: Option<&'a str>,
    pub download: Option<&'a str>,
    pub mirrors: Option<&'a str>,
    pub sources: Option<&'a str>,
    pub server: Option<&'a str>,
    pub shim: Option<&'a str>,
}

impl BackendConfig {
    /// Decodes a validated [`BackendConfig`] from optional TOML texts without accessing disk.
    pub fn from_toml_files(files: BackendTomlFiles<'_>) -> Result<Self> {
        let config = Self {
            runtime: match files.runtime {
                Some(text) => RuntimeConfig::from_toml_str(text)?,
                None => RuntimeConfig::default(),
            },
            cache: match files.cache {
                Some(text) => CacheConfig::from_toml_str(text)?,
                None => CacheConfig::default(),
            },
            download: match files.download {
                Some(text) => DownloadPolicyConfig::from_toml_str(text)?,
                None => DownloadPolicyConfig::default(),
            },
            mirrors: match files.mirrors {
                Some(text) => MirrorsConfig::from_toml_str(text)?,
                None => MirrorsConfig::default(),
            },
            sources: match files.sources {
                Some(text) => SourcesHttpConfig::from_toml_str(text)?,
                None => SourcesHttpConfig::default(),
            },
            server: match files.server {
                Some(text) => ServerBackendConfig::from_toml_str(text)?,
                None => ServerBackendConfig::default(),
            },
            shim: match files.shim {
                Some(text) => ShimConfig::from_toml_str(text)?,
                None => ShimConfig::default(),
            },
        };
        config.validate()?;
        Ok(config)
    }

    /// Loads `backend/*.toml` from an explicit caller-supplied directory.
    /// Absent files fall back to built-in defaults; malformed or unreadable files fail with context.
    pub fn load_dir(dir: &Path) -> Result<Self> {
        let runtime = read_optional_file(&dir.join("runtime.toml"))?;
        let cache = read_optional_file(&dir.join("cache.toml"))?;
        let download = read_optional_file(&dir.join("download.toml"))?;
        let mirrors = read_optional_file(&dir.join("mirrors.toml"))?;
        let sources = read_optional_file(&dir.join("sources.toml"))?;
        let server = read_optional_file(&dir.join("server.toml"))?;
        let shim = read_optional_file(&dir.join("shim.toml"))?;
        Self::from_toml_files(BackendTomlFiles {
            runtime: runtime.as_deref(),
            cache: cache.as_deref(),
            download: download.as_deref(),
            mirrors: mirrors.as_deref(),
            sources: sources.as_deref(),
            server: server.as_deref(),
            shim: shim.as_deref(),
        })
    }

    /// Cross-file validation across all modules.
    pub fn validate(&self) -> Result<()> {
        self.runtime.validate()?;
        self.cache.validate()?;
        self.mirrors.validate()?;
        let _ = self.download_config(&DownloadOverrides::default())?;
        for source in &self.download.sources {
            if source != "official" {
                anyhow::ensure!(
                    self.mirrors.mirrors.contains_key(source),
                    "download.sources references unknown mirror {source:?}; define [mirrors.{source}] in backend/mirrors.toml"
                );
            }
        }
        self.sources.validate()?;
        self.server.validate()?;
        self.shim.validate()?;
        Ok(())
    }

    /// Builds the Host's effective [`DownloadConfig`], applying any explicit CLI overrides.
    pub fn download_config(&self, overrides: &DownloadOverrides) -> Result<DownloadConfig> {
        let base =
            DownloadConfig::from_policy_and_mirrors(self.download.clone(), self.mirrors.clone())?;
        let options = match (overrides.connect_timeout_ms, overrides.read_timeout_ms) {
            (Some(connect), Some(read)) => Some(DownloadOptions {
                connect_timeout: std::time::Duration::from_millis(connect),
                read_timeout: std::time::Duration::from_millis(read),
            }),
            (Some(connect), None) => Some(DownloadOptions {
                connect_timeout: std::time::Duration::from_millis(connect),
                read_timeout: base.options().read_timeout,
            }),
            (None, Some(read)) => Some(DownloadOptions {
                connect_timeout: base.options().connect_timeout,
                read_timeout: std::time::Duration::from_millis(read),
            }),
            (None, None) => None,
        };
        base.with_overrides(overrides.sources.clone(), options)
    }

    /// Builds a Host [`RuntimeEnvironment`] resolving `ModsCacheSelection::Default` via `cache.toml`.
    pub fn runtime_environment(&self) -> Result<RuntimeEnvironment> {
        Ok(RuntimeEnvironment::with_default_cache_path(
            self.cache.resolved_mods_cache_path()?,
        ))
    }

    /// Resolves `ModsCacheSelection::Default` through `backend/cache.toml` `[paths].mods_cache`.
    pub fn resolve_cache_selection(
        &self,
        selection: mcpm_lib::local::cache::mods::ModsCacheSelection,
    ) -> Result<mcpm_lib::local::cache::mods::ModsCacheSelection> {
        match selection {
            mcpm_lib::local::cache::mods::ModsCacheSelection::Default => {
                Ok(mcpm_lib::local::cache::mods::ModsCacheSelection::Directory {
                    path: self.cache.resolved_mods_cache_path()?,
                })
            }
            explicit => Ok(explicit),
        }
    }

    /// Resolves optional custom `conf.toml` template text on the Host if configured in `server.toml`.
    pub fn load_custom_conf_template(&self) -> Result<Option<String>> {
        let path = self.server.defaults.conf_template.trim();
        if path.is_empty() {
            return Ok(None);
        }
        let expanded = mcpm_lib::config::expand_tilde(Path::new(path))?;
        let text = fs::read_to_string(&expanded).with_context(|| {
            format!("failed to read configured server.defaults.conf_template {expanded:?}")
        })?;
        Ok(Some(text))
    }
}

/// Optional per-request CLI overrides layered on top of Host `download.toml` and `mirrors.toml`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DownloadOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connect_timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_timeout_ms: Option<u64>,
}

impl DownloadOverrides {
    pub fn is_empty(&self) -> bool {
        self.sources.is_none()
            && self.connect_timeout_ms.is_none()
            && self.read_timeout_ms.is_none()
    }
}

fn read_optional_file(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("failed to read configuration {path:?}")),
    }
}
