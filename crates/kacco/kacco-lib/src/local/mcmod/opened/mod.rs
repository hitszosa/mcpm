//! Common mod identification metadata supplied independently by mod loaders.

use std::collections::{BTreeSet, HashMap};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::local::{
    cache::mods::{CacheStatus, meta::CachedIdentification},
    mcmod::{ModEntry, dependency::Dependency},
    modloader::ModLoaderKind,
    runtime::RuntimeEnvironment,
};

mod cache;
pub use cache::{
    LoaderCacheMissReason, LoaderCacheUsage, ModCacheReuse, ModOpenCacheReport, ModOpenReport,
};

/// A mod file with independent metadata records from its supplying mod loaders.
#[derive(Debug)]
pub struct ModFile {
    /// The file's path, filename, and enabled state.
    pub entry: ModEntry,
    /// One metadata record per mod loader that recognizes this file.
    /// Records remain separate even when their mod IDs match.
    pub metadata: Vec<ModMeta>,
}

/// Common identification metadata supplied by one mod loader for one mod file.
#[derive(Debug)]
pub struct ModMeta {
    /// The mod ecosystem that supplied this record.
    pub loader: ModLoaderKind,
    /// Only the mods declared directly in this JAR according to the supplying loader.
    pub mods: Vec<ModInfo>,
    /// JARs declared directly inside this JAR, in declaration order.
    /// Every child metadata record must use the same loader as this record.
    pub nested: Vec<NestedModMeta>,
}

impl ModMeta {
    /// Whether this JAR or any declared descendant contains recognized mods.
    pub fn has_mods(&self) -> bool {
        !self.mods.is_empty() || self.nested.iter().any(|child| child.meta.has_mods())
    }
}

/// One declared child JAR and the supplying loader's metadata for it.
#[derive(Debug)]
pub struct NestedModMeta {
    /// Archive member path relative to the immediate parent JAR.
    /// Does not contain an outer filesystem path or synthetic `!` separators.
    pub path: String,
    /// Metadata supplied by the same loader as the parent record.
    /// May contain no direct mods while still having nested JARs.
    pub meta: ModMeta,
}

/// The minimum identification properties of one declared mod.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModInfo {
    /// Display name supplied by the loader, falling back to the mod ID when absent.
    pub name: String,
    /// The mod identifier reported by the supplying loader.
    pub modid: String,
    /// The version string, with loader-supported variable references resolved.
    /// Ordinary strings retain their original values without version parsing.
    /// A loader may supply its format's default when the property is absent.
    pub version: String,
    /// Dependencies reported by the loader; empty when there are none.
    pub dependencies: Vec<Dependency>,
}

/// The caller's decision after a loader identification attempt fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentificationErrorAction {
    /// Try the same loader again. The caller must bound retries if desired.
    Retry,
    /// Keep successful records and continue with the next loader.
    Skip,
    /// Return the current error without returning partial metadata.
    Abort,
}

/// Identifies a mod entry using each unique mod loader in `loaders` (in canonical order).
///
/// Valid cached recognition and non-recognition bypass the loader; missing or
/// unavailable results are identified normally. Cache use is read-only: opening
/// never imports files, creates hard links, changes permissions, or saves metadata.
pub fn open<F>(
    entry: ModEntry,
    loaders: &[ModLoaderKind],
    environment: &RuntimeEnvironment,
    mut on_error: F,
) -> Result<ModOpenReport>
where
    F: FnMut(&ModEntry, ModLoaderKind, usize, &anyhow::Error) -> IdentificationErrorAction,
{
    let mut metadata = Vec::new();
    let cache = environment.mods_cache()?;
    let cached = cache
        .map(|cache| cache.find_metadata(entry.path()))
        .transpose()?
        .flatten();
    tracing::debug!(
        path = %entry.path().display(),
        cache = ?cached.as_ref().map(|entry| (entry.id(), entry.status())),
        "Checked mod cache association"
    );
    let mut usage = HashMap::new();
    let selected: BTreeSet<ModLoaderKind> = loaders.iter().copied().collect();

    for loader in selected {
        if let Some(cached) = &cached {
            let result = if cached.status() != &CacheStatus::Available {
                LoaderCacheUsage::Miss(LoaderCacheMissReason::Unavailable)
            } else if let Some(digest) = cached.digest() {
                match digest.identification(loader.as_str()) {
                    CachedIdentification::Missing => {
                        LoaderCacheUsage::Miss(LoaderCacheMissReason::Missing)
                    }
                    CachedIdentification::Unrecognized => LoaderCacheUsage::Unrecognized,
                    CachedIdentification::Recognized(meta) => match meta.to_mod_meta() {
                        Ok(meta) => {
                            metadata.push(meta);
                            LoaderCacheUsage::Recognized
                        }
                        Err(_) => LoaderCacheUsage::Miss(LoaderCacheMissReason::InvalidMetadata),
                    },
                }
            } else {
                LoaderCacheUsage::Miss(LoaderCacheMissReason::Unavailable)
            };
            usage.insert(loader, result);
            if !matches!(result, LoaderCacheUsage::Miss(_)) {
                continue;
            }
        }
        let mut attempt = 1;
        loop {
            let identified = loader.instance().try_identify(&entry).with_context(|| {
                format!(
                    "loader {:?} failed to identify mod file {:?}",
                    loader.as_str(),
                    entry.path()
                )
            });
            match identified {
                Ok(identified) => {
                    metadata.extend(identified);
                    break;
                }
                Err(error) => match on_error(&entry, loader, attempt, &error) {
                    IdentificationErrorAction::Retry => attempt = attempt.saturating_add(1),
                    IdentificationErrorAction::Skip => break,
                    IdentificationErrorAction::Abort => return Err(error),
                },
            }
        }
    }

    let cache = match cached {
        Some(cached) => ModOpenCacheReport::Matched {
            root: cache
                .map(|cache| cache.path())
                .expect("cache enabled for a match")
                .to_owned(),
            id: cached.id(),
            status: cached.status().clone(),
            loaders: usage,
        },
        None => match cache {
            None => ModOpenCacheReport::Disabled,
            Some(cache) => ModOpenCacheReport::Miss {
                root: cache.path().to_owned(),
            },
        },
    };
    Ok(ModOpenReport {
        file: ModFile { entry, metadata },
        cache,
    })
}
