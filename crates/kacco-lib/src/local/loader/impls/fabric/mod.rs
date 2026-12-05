//! Fabric host loader integration for server launches and client profiles.

use anyhow::Result;
use thiserror::Error;

use crate::local::{
    loader::{Loader, LoaderKind, ServerLoaderIdentity, impls::ClientLibraryError},
    mc::{client::MinecraftVersionManifest, server::ServerLaunch},
    modloader::{ModLoader, ModLoaderKind},
};

mod client;
mod server;

pub use server::supports_game_jar_property;

#[derive(Debug, Default)]
pub struct FabricLoader;

impl Loader for FabricLoader {
    fn kind(&self) -> LoaderKind {
        LoaderKind::Fabric
    }

    fn mod_loader(&self) -> Option<&'static dyn ModLoader> {
        Some(ModLoaderKind::Fabric.instance())
    }

    fn try_identify_server(&self, launch: &ServerLaunch) -> Result<Option<ServerLoaderIdentity>> {
        server::identify(launch)
            .map_err(|source| FabricHostError::ServerIdentification { source }.into())
    }

    fn try_identify_client(&self, manifest: &MinecraftVersionManifest) -> Result<Option<String>> {
        client::identify(manifest)
    }
}

/// Errors reported by Fabric server and client host identification.
#[derive(Debug, Error)]
pub enum FabricHostError {
    #[error("Fabric: failed to identify server launch")]
    ServerIdentification {
        #[source]
        source: anyhow::Error,
    },
    /// Recognized client library declarations are invalid.
    #[error("Fabric: failed to identify client loader version")]
    ClientIdentification {
        #[source]
        source: ClientLibraryError,
    },
}
