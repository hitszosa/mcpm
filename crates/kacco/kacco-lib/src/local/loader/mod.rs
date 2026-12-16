//! Host runtime loader identities, server/client static identification, and capability
//! composition for Mod and Plugin ecosystems.

use std::{
    fmt::{self, Debug},
    str::FromStr,
};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{
    mc::{client::MinecraftVersionManifest, server::ServerLaunch},
    modloader::ModLoader,
    pluginloader::PluginLoader,
};

pub mod impls;

/// Closed set of built-in host loaders (server runtimes and client mod loaders).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoaderKind {
    Forge,
    NeoForge,
    Fabric,
    Paper,
    Purpur,
    Folia,
    Leaves,
}

impl LoaderKind {
    /// All built-in host loaders in canonical order.
    pub const ALL: &'static [Self] = &[
        Self::Forge,
        Self::NeoForge,
        Self::Fabric,
        Self::Paper,
        Self::Purpur,
        Self::Folia,
        Self::Leaves,
    ];

    /// Stable lowercase identifier used in `.mcpm/server.json` and serialized metadata.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Forge => "forge",
            Self::NeoForge => "neoforge",
            Self::Fabric => "fabric",
            Self::Paper => "paper",
            Self::Purpur => "purpur",
            Self::Folia => "folia",
            Self::Leaves => "leaves",
        }
    }

    /// Human-readable display name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Forge => "Forge",
            Self::NeoForge => "NeoForge",
            Self::Fabric => "Fabric",
            Self::Paper => "Paper",
            Self::Purpur => "Purpur",
            Self::Folia => "Folia",
            Self::Leaves => "Leaves",
        }
    }

    /// Returns the static host loader implementation.
    pub fn instance(self) -> &'static dyn Loader {
        match self {
            Self::Forge => &impls::fml::forge::ForgeLoader,
            Self::NeoForge => &impls::fml::neoforge::NeoForgeLoader,
            Self::Fabric => &impls::fabric::FabricLoader,
            Self::Paper => &impls::paperclip::PaperLoader,
            Self::Purpur => &impls::paperclip::PurpurLoader,
            Self::Folia => &impls::paperclip::FoliaLoader,
            Self::Leaves => &impls::paperclip::LeavesLoader,
        }
    }
}

impl fmt::Display for LoaderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for LoaderKind {
    type Err = ParseLoaderKindError;

    fn from_str(input: &str) -> std::result::Result<Self, Self::Err> {
        match input {
            "forge" => Ok(Self::Forge),
            "neoforge" => Ok(Self::NeoForge),
            "fabric" => Ok(Self::Fabric),
            "paper" => Ok(Self::Paper),
            "purpur" => Ok(Self::Purpur),
            "folia" => Ok(Self::Folia),
            "leaves" => Ok(Self::Leaves),
            other => Err(ParseLoaderKindError {
                value: other.to_owned(),
            }),
        }
    }
}

/// Error returned when a string does not match a built-in [`LoaderKind`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("unknown loader {value:?}; expected forge, neoforge, fabric, paper, purpur, folia, or leaves")]
pub struct ParseLoaderKindError {
    pub value: String,
}

/// A recognized host loader and its declared version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderInfo {
    pub loader: LoaderKind,
    pub version: String,
}

/// Version evidence returned by one server loader implementation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerLoaderIdentity {
    pub minecraft_version: String,
    pub version: String,
}

/// A host runtime loader that identifies local server/client installations and
/// exposes orthogonal Mod and Plugin ecosystem capabilities.
pub trait Loader: Send + Sync + Debug {
    /// Returns this loader's closed identity.
    fn kind(&self) -> LoaderKind;

    /// Returns this loader's display name.
    fn name(&self) -> &'static str {
        self.kind().name()
    }

    /// Returns the Mod ecosystem capability when this host loads mods.
    fn mod_loader(&self) -> Option<&'static dyn ModLoader> {
        None
    }

    /// Returns the Plugin ecosystem capability when this host loads plugins.
    fn plugin_loader(&self) -> Option<&'static dyn PluginLoader> {
        None
    }

    /// Verifies a statically parsed Java server entry using local evidence.
    ///
    /// Unrecognized entries return `Ok(None)`; missing or conflicting identity evidence
    /// returns an implementation-specific error. No execution or downloads occur.
    fn try_identify_server(&self, _launch: &ServerLaunch) -> Result<Option<ServerLoaderIdentity>> {
        Ok(None)
    }

    /// Identifies this loader in client profile declarations and returns its loader version.
    ///
    /// Performs no I/O. `Ok(None)` means unrecognized, including server-only loaders.
    /// Malformed recognized declarations must return an implementation error, not `Ok(None)`.
    fn try_identify_client(&self, _manifest: &MinecraftVersionManifest) -> Result<Option<String>> {
        Ok(None)
    }
}
