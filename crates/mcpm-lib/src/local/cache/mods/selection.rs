//! Transportable Mod cache location selection and the shared default-directory policy.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::ModsCacheDir;
use crate::{config::expand_tilde, local::cache::DEFAULT_MODS_CACHE_PATH};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ModsCacheSelection {
    Default,
    Directory { path: PathBuf },
}

impl ModsCacheSelection {
    /// Resolves a location without I/O using the built-in default path.
    pub fn path(&self) -> Result<PathBuf> {
        self.path_with_default(None)
    }

    /// Resolves a location without I/O, using `configured_default` when `Self::Default` is selected.
    pub fn path_with_default(&self, configured_default: Option<&Path>) -> Result<PathBuf> {
        match self {
            Self::Default => match configured_default {
                Some(path) => expand_tilde(path),
                None => expand_tilde(Path::new(DEFAULT_MODS_CACHE_PATH)),
            },
            Self::Directory { path } => Ok(path.clone()),
        }
    }

    /// Defaults initialize an absent/empty root; explicit locations must be valid.
    pub fn open(self) -> Result<ModsCacheDir> {
        self.open_with_default(None)
    }

    /// Opens the selected cache, resolving `Self::Default` against `configured_default`.
    pub fn open_with_default(self, configured_default: Option<&Path>) -> Result<ModsCacheDir> {
        let path = self.path_with_default(configured_default)?;
        match self {
            Self::Default => ModsCacheDir::initialize(path),
            Self::Directory { .. } => ModsCacheDir::new(path),
        }
    }
}
