//! Host execution configuration (`backend/*.toml`) and caller-injected runtime context.
//!
//! `kacco` never proactively reads user config directories; callers (`mcpm` locally, `kaccod`
//! remotely, tests, or other frontends) construct [`BackendConfig`] explicitly via
//! [`BackendConfig::from_toml_files`], [`BackendConfig::load_dir`], or [`Default`] and install it
//! via [`init`] or [`scope`].

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result};
use kacco_exec::service::control::{BroadcastLevel, BroadcastRecord};
use kacco_lib::{
    download::{
        DownloadConfig, DownloadOptions, DownloadPolicyConfig, Downloader, MirrorObserver,
        sources::{MirrorsConfig, downloader_with_observer},
    },
    local::{cache::CacheConfig, runtime::RuntimeEnvironment},
};
use serde::{Deserialize, Serialize};

pub use kacco_lib::config::{AppLayout, layout};

mod context;
pub use context::{current, init, scope};
mod migration;
mod runtime;
pub use runtime::{
    DEFAULT_PARALLELISM, RuntimeConfig, RuntimeExecutionConfig, RuntimeLoggingConfig,
};
mod server;
pub use server::{ServerBackendConfig, ServerDefaultsConfig};
mod shim;
pub use shim::{ShimConfig, ShimLimitsConfig, ShimRuntimeConfig, ShimTimeoutsConfig};

/// Complete Host-side backend configuration assembled from modular `backend/*.toml` files.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BackendConfig {
    pub runtime: RuntimeConfig,
    pub cache: CacheConfig,
    pub download: DownloadPolicyConfig,
    pub mirrors: MirrorsConfig,
    pub server: ServerBackendConfig,
    pub shim: ShimConfig,
    /// Caller-injected fallback HTTP User-Agent used when `download.toml` leaves `user_agent` unset.
    #[serde(skip)]
    pub default_user_agent: Option<String>,
    /// Optional explicit daemon executable used to spawn `kaccod shim` (runtime-only, never persisted).
    #[serde(skip)]
    pub daemon_executable: Option<PathBuf>,
    /// Optional explicit directory containing bundled release artifacts (runtime-only, never persisted).
    #[serde(skip)]
    pub artifacts_dir: Option<PathBuf>,
}

/// Optional TOML document contents for each file in a `backend/` directory.
#[derive(Debug, Default, Clone, Copy)]
pub struct BackendTomlFiles<'a> {
    pub runtime: Option<&'a str>,
    pub cache: Option<&'a str>,
    pub download: Option<&'a str>,
    pub mirrors: Option<&'a str>,
    pub server: Option<&'a str>,
    pub shim: Option<&'a str>,
}

impl BackendConfig {
    /// Sets the caller-injected fallback HTTP `User-Agent` (never persisted to `download.toml`).
    pub fn with_default_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        let value = user_agent.into();
        let trimmed = value.trim();
        self.default_user_agent = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        self
    }

    /// Sets the explicit daemon executable used when spawning `kaccod shim`.
    pub fn with_daemon_executable(mut self, path: PathBuf) -> Self {
        self.daemon_executable = Some(path);
        self
    }

    /// Sets an explicit directory for locating bundled release artifacts.
    pub fn with_artifacts_dir(mut self, dir: PathBuf) -> Self {
        self.artifacts_dir = Some(dir);
        self
    }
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
            server: match files.server {
                Some(text) => ServerBackendConfig::from_toml_str(text)?,
                None => ServerBackendConfig::default(),
            },
            shim: match files.shim {
                Some(text) => ShimConfig::from_toml_str(text)?,
                None => ShimConfig::default(),
            },
            default_user_agent: None,
            daemon_executable: None,
            artifacts_dir: None,
        };
        config.validate()?;
        Ok(config)
    }

    /// Loads `backend/*.toml` from an explicit caller-supplied directory, upgrading legacy v1
    /// network configs atomically in place first.
    /// Absent files fall back to built-in defaults; malformed or unreadable files fail with context.
    pub fn load_dir(dir: &Path) -> Result<Self> {
        migration::migrate_backend_dir_if_needed(dir)?;
        let runtime = read_optional_file(&dir.join("runtime.toml"))?;
        let cache = read_optional_file(&dir.join("cache.toml"))?;
        let download = read_optional_file(&dir.join("download.toml"))?;
        let mirrors = read_optional_file(&dir.join("mirrors.toml"))?;
        let server = read_optional_file(&dir.join("server.toml"))?;
        let shim = read_optional_file(&dir.join("shim.toml"))?;
        Self::from_toml_files(BackendTomlFiles {
            runtime: runtime.as_deref(),
            cache: cache.as_deref(),
            download: download.as_deref(),
            mirrors: mirrors.as_deref(),
            server: server.as_deref(),
            shim: shim.as_deref(),
        })
    }

    /// Cross-file validation across all modules.
    pub fn validate(&self) -> Result<()> {
        self.runtime.validate()?;
        self.cache.validate()?;
        self.mirrors.validate()?;
        let _ = self.download_config(&MirrorOverrides::default())?;
        for mirror in &self.download.mirrors {
            if mirror != "official" {
                anyhow::ensure!(
                    self.mirrors.mirrors.contains_key(mirror),
                    "download.mirrors references unknown mirror {mirror:?}; define [mirrors.{mirror}] in backend/mirrors.toml"
                );
            }
        }
        self.server.validate()?;
        self.shim.validate()?;
        Ok(())
    }

    /// Builds the Host's effective [`DownloadConfig`], applying any explicit per-request overrides.
    pub fn download_config(&self, overrides: &MirrorOverrides) -> Result<DownloadConfig> {
        let mut base =
            DownloadConfig::from_policy_and_mirrors(self.download.clone(), self.mirrors.clone())?;
        if let Some(default_ua) = &self.default_user_agent {
            base = base.with_default_user_agent(default_ua.clone());
        }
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
        base.with_overrides(overrides.mirrors.clone(), options)
    }

    /// Builds the Host's effective [`Downloader`] with mirror copyright broadcasts attached.
    pub fn build_downloader(&self, overrides: &MirrorOverrides) -> Result<Downloader> {
        let config = self.download_config(overrides)?;
        Self::build_downloader_from_config(&config)
    }

    /// Builds a [`Downloader`] from a resolved [`DownloadConfig`] with mirror copyright broadcasts
    /// attached so third-party mirror notices emit identically across local and remote hosts.
    pub fn build_downloader_from_config(config: &DownloadConfig) -> Result<Downloader> {
        let observer: MirrorObserver = Arc::new(|usage| {
            let name = usage.display_name.unwrap_or(usage.source_id);
            let id = usage.source_id;
            let mut message = kacco_rich::rich!(
                "Using mirror [{name}](primary) (`{id}`) for downloads and metadata requests. Credentials and API keys are never sent to mirrors."
            );
            message.extend(usage.copyright.clone());
            kacco_exec::broadcast::emit(BroadcastRecord {
                key: Some(format!("mirror:{id}")),
                level: BroadcastLevel::Notice,
                message,
            });
        });
        downloader_with_observer(config, Some(observer))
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
        selection: kacco_lib::local::cache::mods::ModsCacheSelection,
    ) -> Result<kacco_lib::local::cache::mods::ModsCacheSelection> {
        match selection {
            kacco_lib::local::cache::mods::ModsCacheSelection::Default => {
                Ok(kacco_lib::local::cache::mods::ModsCacheSelection::Directory {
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
        let expanded = kacco_lib::config::expand_tilde(Path::new(path))?;
        let text = fs::read_to_string(&expanded).with_context(|| {
            format!("failed to read configured server.defaults.conf_template {expanded:?}")
        })?;
        Ok(Some(text))
    }
}

/// Optional per-request overrides layered on top of Host `download.toml` and `mirrors.toml`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MirrorOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mirrors: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connect_timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_timeout_ms: Option<u64>,
}

impl MirrorOverrides {
    pub fn is_empty(&self) -> bool {
        self.mirrors.is_none()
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
