//! Host-owned compatibility defaults, with explicit per-field intent from CLI expressions.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use kacco_lib::local::{
    mc::server::{MinecraftServer, ServerLoader},
    modloader::ModLoaderInfo,
};
use serde::{Deserialize, Serialize};

/// Explains why a registered server does not provide a mod loader capability.
pub(crate) fn no_mod_loader_reason(server: &MinecraftServer) -> String {
    match &server.metadata().loader {
        ServerLoader::Vanilla => format!(
            "server {:?} is Vanilla and has no mod loader",
            server.path()
        ),
        ServerLoader::Unrecognized => {
            format!("server {:?} has an unrecognized loader", server.path())
        }
        ServerLoader::Known { kind, .. } if server.plugin_loader().is_some() => format!(
            "server {:?} uses {} (a plugin server core) and has no mod loader",
            server.path(),
            kind.name()
        ),
        ServerLoader::Known { kind, .. } => format!(
            "server {:?} uses {} and has no mod loader",
            server.path(),
            kind.name()
        ),
    }
}

/// Loads a registered local server and verifies that its host loader supports mods.
pub(crate) fn load_modded_server(path: PathBuf) -> Result<(MinecraftServer, ModLoaderInfo)> {
    let server = crate::workspace::load_server(path)?;
    let loader = server
        .mod_loader()
        .with_context(|| no_mod_loader_reason(&server))?;
    Ok((server, loader))
}

/// A false field preserves explicit filters, including an explicitly cleared wildcard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Context {
    pub path: PathBuf,
    pub default_version: bool,
    pub default_loader: bool,
}
impl Context {
    pub(crate) fn apply(self, versions: &mut Vec<String>, loaders: &mut Vec<String>) -> Result<()> {
        let need_version = self.default_version && versions.is_empty();
        let need_loader = self.default_loader && loaders.is_empty();
        if !need_version && !need_loader {
            crate::workspace::require_current_server_if_registered(&self.path)?;
            return Ok(());
        }
        let (server, loader) = load_modded_server(self.path)?;
        if need_version {
            versions.push(server.metadata().minecraft_version.clone());
        }
        if need_loader {
            loaders.push(loader.loader.instance().source_loader_id().to_owned());
        }
        Ok(())
    }
}
