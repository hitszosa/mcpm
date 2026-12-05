//! Static built-in [`PluginLoader`] implementations for Paper-family server cores.

use super::PluginLoader;

/// Plugin ecosystem capability for Paper servers.
#[derive(Debug, Default)]
pub struct PaperPluginLoader;

impl PluginLoader for PaperPluginLoader {
    fn id(&self) -> &'static str {
        "paper"
    }

    fn name(&self) -> &'static str {
        "Paper"
    }

    fn compatible_source_loaders(&self) -> &'static [&'static str] {
        &["paper", "spigot", "bukkit"]
    }
}

/// Plugin ecosystem capability for Purpur servers.
#[derive(Debug, Default)]
pub struct PurpurPluginLoader;

impl PluginLoader for PurpurPluginLoader {
    fn id(&self) -> &'static str {
        "purpur"
    }

    fn name(&self) -> &'static str {
        "Purpur"
    }

    fn compatible_source_loaders(&self) -> &'static [&'static str] {
        &["purpur", "paper", "spigot", "bukkit"]
    }
}

/// Plugin ecosystem capability for Leaves servers.
#[derive(Debug, Default)]
pub struct LeavesPluginLoader;

impl PluginLoader for LeavesPluginLoader {
    fn id(&self) -> &'static str {
        "leaves"
    }

    fn name(&self) -> &'static str {
        "Leaves"
    }

    fn compatible_source_loaders(&self) -> &'static [&'static str] {
        &["leaves", "paper", "spigot", "bukkit"]
    }
}

/// Plugin ecosystem capability for Folia servers.
#[derive(Debug, Default)]
pub struct FoliaPluginLoader;

impl PluginLoader for FoliaPluginLoader {
    fn id(&self) -> &'static str {
        "folia"
    }

    fn name(&self) -> &'static str {
        "Folia"
    }

    fn compatible_source_loaders(&self) -> &'static [&'static str] {
        &["folia"]
    }

    fn requires_folia_support(&self) -> bool {
        true
    }
}
