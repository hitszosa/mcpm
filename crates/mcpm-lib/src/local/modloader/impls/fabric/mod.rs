//! Fabric mod archive identification and dependency matching.

use anyhow::Result;

use super::utils::archive;
use crate::local::{
    mcmod::{
        ModEntry, ModInfo, ModMeta,
        dependency::{Dependency, DependencyMatch},
    },
    modloader::{ModLoader, ModLoaderKind},
};

mod constraints;
mod error;
pub(crate) mod matching;
mod metadata;

pub use error::FabricError;

#[derive(Debug, Default)]
pub struct FabricModLoader;

impl ModLoader for FabricModLoader {
    fn kind(&self) -> ModLoaderKind {
        ModLoaderKind::Fabric
    }

    fn builtin_mod_id(&self) -> &'static str {
        "fabricloader"
    }

    fn matches_dependency(&self, candidate: &ModInfo, dependency: &Dependency) -> DependencyMatch {
        matching::matches(candidate, dependency)
    }

    fn try_identify(&self, entry: &ModEntry) -> Result<Option<ModMeta>> {
        let mut archive = archive::open(entry).map_err(|source| FabricError::OpenArchive {
            path: entry.path().to_owned(),
            source,
        })?;
        let root = metadata::read_archive(&mut archive, entry.path())?;
        let metadata = archive::collect(
            &mut archive,
            root,
            entry.path(),
            self.kind(),
            metadata::read_archive,
        )
        .map_err(|source| FabricError::NestedIdentification {
            path: entry.path().to_owned(),
            source,
        })?;
        if !metadata.has_mods() {
            return Ok(None);
        }
        Ok(Some(metadata))
    }
}
