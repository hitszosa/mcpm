//! Paperclip and Leavesclip server host loaders (Paper, Purpur, Folia, Leaves) and
//! static vanilla patch target extraction.

use anyhow::Result;
use thiserror::Error;

use crate::local::{
    loader::{Loader, LoaderKind, ServerLoaderIdentity},
    mc::server::ServerLaunch,
    pluginloader::{
        PluginLoader,
        impls::{FoliaPluginLoader, LeavesPluginLoader, PaperPluginLoader, PurpurPluginLoader},
    },
};

mod patch;
pub use patch::{VanillaPatchTarget, inspect_vanilla_patch_target};

mod detect;
mod format;

/// Paper server host loader.
#[derive(Debug, Default)]
pub struct PaperLoader;

impl Loader for PaperLoader {
    fn kind(&self) -> LoaderKind {
        LoaderKind::Paper
    }

    fn plugin_loader(&self) -> Option<&'static dyn PluginLoader> {
        Some(&PaperPluginLoader)
    }

    fn try_identify_server(&self, launch: &ServerLaunch) -> Result<Option<ServerLoaderIdentity>> {
        identify_for(launch, LoaderKind::Paper)
    }
}

/// Purpur server host loader.
#[derive(Debug, Default)]
pub struct PurpurLoader;

impl Loader for PurpurLoader {
    fn kind(&self) -> LoaderKind {
        LoaderKind::Purpur
    }

    fn plugin_loader(&self) -> Option<&'static dyn PluginLoader> {
        Some(&PurpurPluginLoader)
    }

    fn try_identify_server(&self, launch: &ServerLaunch) -> Result<Option<ServerLoaderIdentity>> {
        identify_for(launch, LoaderKind::Purpur)
    }
}

/// Folia server host loader.
#[derive(Debug, Default)]
pub struct FoliaLoader;

impl Loader for FoliaLoader {
    fn kind(&self) -> LoaderKind {
        LoaderKind::Folia
    }

    fn plugin_loader(&self) -> Option<&'static dyn PluginLoader> {
        Some(&FoliaPluginLoader)
    }

    fn try_identify_server(&self, launch: &ServerLaunch) -> Result<Option<ServerLoaderIdentity>> {
        identify_for(launch, LoaderKind::Folia)
    }
}

/// Leaves server host loader.
#[derive(Debug, Default)]
pub struct LeavesLoader;

impl Loader for LeavesLoader {
    fn kind(&self) -> LoaderKind {
        LoaderKind::Leaves
    }

    fn plugin_loader(&self) -> Option<&'static dyn PluginLoader> {
        Some(&LeavesPluginLoader)
    }

    fn try_identify_server(&self, launch: &ServerLaunch) -> Result<Option<ServerLoaderIdentity>> {
        identify_for(launch, LoaderKind::Leaves)
    }
}

fn identify_for(launch: &ServerLaunch, loader: LoaderKind) -> Result<Option<ServerLoaderIdentity>> {
    detect::identify(launch, loader)
}

/// Errors reported by Paperclip/Leavesclip server host identification.
#[derive(Debug, Error)]
pub enum PaperclipHostError {
    #[error("failed to inspect Paperclip/Leavesclip archive")]
    Archive {
        #[source]
        source: anyhow::Error,
    },
    #[error("{}: failed to identify server launch", .loader.name())]
    ServerIdentification {
        loader: LoaderKind,
        #[source]
        source: anyhow::Error,
    },
}
