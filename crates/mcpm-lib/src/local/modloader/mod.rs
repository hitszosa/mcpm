//! Mod archive identification interfaces, dependency matching contracts, and the closed
//! built-in [`ModLoaderKind`] registry.

use std::{
    fmt::{self, Debug},
    str::FromStr,
};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::mcmod::{
    ModEntry, ModInfo, ModMeta,
    dependency::{Dependency, DependencyMatch},
};

pub mod impls;

/// Closed set of built-in mod ecosystems supported by local mod identification,
/// metadata caching, and dependency matching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModLoaderKind {
    Forge,
    NeoForge,
    Fabric,
}

impl ModLoaderKind {
    /// All built-in mod ecosystems in canonical order.
    pub const ALL: &'static [Self] = &[Self::Forge, Self::NeoForge, Self::Fabric];

    /// Stable lowercase identifier used in serialized metadata, caches, and source filters.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Forge => "forge",
            Self::NeoForge => "neoforge",
            Self::Fabric => "fabric",
        }
    }

    /// Human-readable display name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Forge => "Forge",
            Self::NeoForge => "NeoForge",
            Self::Fabric => "Fabric",
        }
    }

    /// Returns the static implementation for this mod ecosystem.
    pub fn instance(self) -> &'static dyn ModLoader {
        match self {
            Self::Forge => &impls::fml::forge::ForgeModLoader,
            Self::NeoForge => &impls::fml::neoforge::NeoForgeModLoader,
            Self::Fabric => &impls::fabric::FabricModLoader,
        }
    }
}

impl fmt::Display for ModLoaderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ModLoaderKind {
    type Err = ParseModLoaderKindError;

    fn from_str(input: &str) -> std::result::Result<Self, Self::Err> {
        match input {
            "forge" => Ok(Self::Forge),
            "neoforge" => Ok(Self::NeoForge),
            "fabric" => Ok(Self::Fabric),
            other => Err(ParseModLoaderKindError {
                value: other.to_owned(),
            }),
        }
    }
}

/// Error returned when a string does not match a built-in [`ModLoaderKind`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("unknown mod loader {value:?}; expected forge, neoforge, or fabric")]
pub struct ParseModLoaderKindError {
    pub value: String,
}

/// A recognized mod loader ecosystem and its declared version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModLoaderInfo {
    pub loader: ModLoaderKind,
    pub version: String,
}

/// Mod archive identification and dependency matching capability.
pub trait ModLoader: Send + Sync + Debug {
    /// Returns this mod ecosystem's closed identity.
    fn kind(&self) -> ModLoaderKind;

    /// Returns this mod ecosystem's display name.
    fn name(&self) -> &'static str {
        self.kind().name()
    }

    /// Virtual mod ID injected for the loader itself in local dependency graphs
    /// (for example `"fabricloader"` for Fabric, `"forge"` for Forge).
    fn builtin_mod_id(&self) -> &'static str;

    /// Loader tag used when querying remote package sources (such as Modrinth or CurseForge).
    fn source_loader_id(&self) -> &'static str {
        self.kind().as_str()
    }

    /// Tests a candidate against the identity and version conditions of a dependency
    /// supplied by this mod loader, using this loader's matching rules.
    ///
    /// Pure predicate with no I/O. Return [`DependencyMatch::Unknown`] when information
    /// is insufficient or evaluation is unsupported.
    fn matches_dependency(
        &self,
        _candidate: &ModInfo,
        _dependency: &Dependency,
    ) -> DependencyMatch {
        DependencyMatch::Unknown
    }

    /// Attempts to identify the mod file referenced by `entry` for this mod loader.
    ///
    /// Disabled files can also be identified; enabled state does not determine loader
    /// compatibility. Malformed recognized metadata must return an error, not `Ok(None)`.
    fn try_identify(&self, entry: &ModEntry) -> Result<Option<ModMeta>>;
}
