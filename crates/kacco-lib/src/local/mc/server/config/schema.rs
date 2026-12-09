//! Co-located configuration schemas for Minecraft Server `conf.toml` and `launch.toml`.

// Imports

use crate::local::managed::schema::ConfigSchema;

use super::{LaunchConfig, ServerConfig};

/// Returns the strict schema derived from [`ServerConfig`] (`conf.toml`).
pub fn conf_schema() -> ConfigSchema {
    ConfigSchema::of::<ServerConfig>()
}

/// Returns the strict schema derived from [`LaunchConfig`] (`launch.toml`).
pub fn launch_schema() -> ConfigSchema {
    ConfigSchema::of::<LaunchConfig>()
}
