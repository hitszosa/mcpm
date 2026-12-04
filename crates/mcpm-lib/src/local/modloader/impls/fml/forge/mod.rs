//! Forge mod archive identification and dependency matching.

use anyhow::Result;

use super::super::utils::archive;
use crate::local::{
    mcmod::{
        ModEntry, ModInfo, ModMeta,
        dependency::{Dependency, DependencyMatch},
    },
    modloader::{ModLoader, ModLoaderKind},
};

mod error;
mod metadata;

pub use error::ForgeError;

#[derive(Debug, Default)]
pub struct ForgeModLoader;

impl ModLoader for ForgeModLoader {
    fn kind(&self) -> ModLoaderKind {
        ModLoaderKind::Forge
    }

    fn builtin_mod_id(&self) -> &'static str {
        "forge"
    }

    fn matches_dependency(&self, candidate: &ModInfo, dependency: &Dependency) -> DependencyMatch {
        super::matching::matches(candidate, dependency)
    }

    fn try_identify(&self, entry: &ModEntry) -> Result<Option<ModMeta>> {
        let mut archive = archive::open(entry).map_err(|source| ForgeError::OpenArchive {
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
        .map_err(|source| ForgeError::NestedIdentification {
            path: entry.path().to_owned(),
            source,
        })?;
        if !metadata.has_mods() {
            return Ok(None);
        }
        Ok(Some(metadata))
    }
}
