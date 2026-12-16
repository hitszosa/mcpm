//! Mod archive container interfaces.

use anyhow::Result;

use crate::local::{
    mcmod::{ModDirectory, ModEntry},
    modloader::ModLoaderInfo,
};

#[derive(Debug, Clone)]
pub struct ModContainer {
    loader: ModLoaderInfo,
    dir: ModDirectory,
}

impl ModContainer {
    pub fn new(loader: ModLoaderInfo, dir: ModDirectory) -> Self {
        Self { loader, dir }
    }

    pub fn loader(&self) -> &ModLoaderInfo {
        &self.loader
    }

    pub fn directory(&self) -> &ModDirectory {
        &self.dir
    }

    pub fn mods(&self) -> Result<Vec<ModEntry>> {
        self.dir.entries()
    }
}
