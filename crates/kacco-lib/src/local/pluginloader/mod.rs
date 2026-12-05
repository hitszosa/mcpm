//! Plugin ecosystem capability contracts for server loaders.

use std::fmt::Debug;

pub mod impls;

/// Plugin-side capability exposed by server loaders that run Bukkit/Paper-family plugins.
///
/// Implementations supply static compatibility metadata as the single source of truth
/// without assuming concrete remote sources or local archive implementations.
pub trait PluginLoader: Send + Sync + Debug {
    /// Stable lowercase identifier for this plugin ecosystem.
    fn id(&self) -> &'static str;

    /// Human-readable display name for this plugin ecosystem.
    fn name(&self) -> &'static str;

    /// Upstream source loader identifiers compatible with this server core, ordered from
    /// most specific to broadest compatibility.
    fn compatible_source_loaders(&self) -> &'static [&'static str];

    /// Whether plugins must explicitly declare Folia regionized-multithreading support.
    fn requires_folia_support(&self) -> bool {
        false
    }
}
