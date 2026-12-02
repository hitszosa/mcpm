//! Single TOML codec for Host cache path and default file transfer policies (`backend/cache.toml`).

use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use super::CacheLinkPreference;
use crate::config::{ensure_version, expand_tilde};

pub const DEFAULT_MODS_CACHE_PATH: &str = "~/.mcpm/cache/mods";

/// Host cache location and file transfer strategy defaults (`backend/cache.toml`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CacheConfig {
    pub paths: CachePathsConfig,
    pub transfer: TransferDefaultsConfig,
}

impl CacheConfig {
    pub fn from_toml_str(input: &str) -> Result<Self> {
        let doc: Document =
            toml::from_str(input).context("invalid backend/cache.toml configuration")?;
        ensure_version(doc.version, 1, "cache.toml")?;
        let config = Self {
            paths: doc.paths,
            transfer: doc.transfer,
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.paths.mods_cache.as_os_str().is_empty(),
            "cache.paths.mods_cache must not be empty"
        );
        Ok(())
    }

    /// Resolves `paths.mods_cache`, expanding a leading `~` against the executing Host's home.
    pub fn resolved_mods_cache_path(&self) -> Result<PathBuf> {
        expand_tilde(&self.paths.mods_cache)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CachePathsConfig {
    pub mods_cache: PathBuf,
}

impl Default for CachePathsConfig {
    fn default() -> Self {
        Self {
            mods_cache: PathBuf::from(DEFAULT_MODS_CACHE_PATH),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TransferDefaultsConfig {
    pub backup_create: CacheLinkPreference,
    pub backup_apply: CacheLinkPreference,
    pub cache_import: CacheLinkPreference,
    pub cache_export: CacheLinkPreference,
    pub mods_cache: CacheLinkPreference,
}

impl Default for TransferDefaultsConfig {
    fn default() -> Self {
        Self {
            backup_create: CacheLinkPreference::HardLink,
            backup_apply: CacheLinkPreference::Copy,
            cache_import: CacheLinkPreference::Copy,
            cache_export: CacheLinkPreference::Copy,
            mods_cache: CacheLinkPreference::Copy,
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Document {
    version: u32,
    paths: CachePathsConfig,
    transfer: TransferDefaultsConfig,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            version: 1,
            paths: CachePathsConfig::default(),
            transfer: TransferDefaultsConfig::default(),
        }
    }
}
