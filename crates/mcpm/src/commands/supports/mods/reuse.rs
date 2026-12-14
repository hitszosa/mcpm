//! Shared CLI cache selection; all directory and identification behavior belongs to the library.

use std::path::PathBuf;

use clap::Args;
use kacco_lib::local::cache::mods::ModsCacheSelection;

#[derive(Debug, Args)]
pub(in crate::commands) struct CacheArgs {
    /// Disable the default read-only cache and identify files directly.
    #[arg(long, conflicts_with = "cache_dir")]
    no_cache: bool,
    /// Use this initialized cache instead of ~/.mcpm/cache/mods on the file host.
    #[arg(long, value_name = "PATH")]
    cache_dir: Option<PathBuf>,
}

impl CacheArgs {
    pub fn is_explicit(&self) -> bool {
        self.no_cache || self.cache_dir.is_some()
    }

    pub fn selection(self) -> Option<ModsCacheSelection> {
        if self.no_cache {
            None
        } else {
            Some(match self.cache_dir {
                Some(path) => ModsCacheSelection::Directory { path },
                None => ModsCacheSelection::Default,
            })
        }
    }
}

/// Per-operation query policy shared with Server commands; it never selects a directory.
#[derive(Debug, Args, Default)]
pub(in crate::commands) struct QueryArgs {
    /// Identify files directly without querying the configured Mod cache.
    #[arg(long)]
    pub no_cache: bool,
}
