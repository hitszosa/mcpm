//! NeoForge host loader integration for server launches and client profiles.

use anyhow::Result;
use thiserror::Error;

use crate::local::{
    loader::{Loader, LoaderKind, ServerLoaderIdentity, impls::ClientLibraryError},
    mc::{client::MinecraftVersionManifest, server::ServerLaunch},
    modloader::{ModLoader, ModLoaderKind},
};

mod client;
mod server;

#[derive(Debug, Default)]
pub struct NeoForgeLoader;

impl Loader for NeoForgeLoader {
    fn kind(&self) -> LoaderKind {
        LoaderKind::NeoForge
    }

    fn mod_loader(&self) -> Option<&'static dyn ModLoader> {
        Some(ModLoaderKind::NeoForge.instance())
    }

    fn try_identify_server(&self, launch: &ServerLaunch) -> Result<Option<ServerLoaderIdentity>> {
        server::identify(launch)
            .map_err(|source| NeoForgeHostError::ServerIdentification { source }.into())
    }

    fn try_identify_client(&self, manifest: &MinecraftVersionManifest) -> Result<Option<String>> {
        client::identify(manifest)
    }
}

/// Errors reported by NeoForge server and client host identification.
#[derive(Debug, Error)]
pub enum NeoForgeHostError {
    #[error("NeoForge: failed to identify server launch")]
    ServerIdentification {
        #[source]
        source: anyhow::Error,
    },
    /// Recognized client library declarations are invalid.
    #[error("NeoForge: failed to identify client loader version")]
    ClientIdentification {
        #[source]
        source: ClientLibraryError,
    },
}
