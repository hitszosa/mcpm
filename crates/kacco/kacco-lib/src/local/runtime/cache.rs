//! A shared cache selection opened lazily through the cache owner's directory policy.

use std::{path::PathBuf, sync::OnceLock};

use anyhow::Result;

use crate::local::cache::mods::{ModsCacheDir, ModsCacheSelection};

/// A successful open is retained; failures remain contextual errors and may be retried.
#[derive(Debug)]
pub struct RuntimeCache {
    selection: ModsCacheSelection,
    default_path: Option<PathBuf>,
    directory: OnceLock<ModsCacheDir>,
}

impl RuntimeCache {
    pub fn new(selection: ModsCacheSelection) -> Self {
        Self::with_default_path(selection, None)
    }

    pub fn with_default_path(
        selection: ModsCacheSelection,
        default_path: Option<PathBuf>,
    ) -> Self {
        Self {
            selection,
            default_path,
            directory: OnceLock::new(),
        }
    }

    pub fn selection(&self) -> &ModsCacheSelection {
        &self.selection
    }

    pub fn open(&self) -> Result<&ModsCacheDir> {
        if let Some(directory) = self.directory.get() {
            return Ok(directory);
        }
        // Concurrent first opens are safe: cache initialization coordinates writers.
        // Only a successful directory becomes the shared resource.
        let directory = self
            .selection
            .clone()
            .open_with_default(self.default_path.as_deref())?;
        Ok(self.directory.get_or_init(|| directory))
    }
}
