//! Host-level default schemas for server Java resolution, RCON, and auto-restart policies.
//!
//! Neutral Java and auto-restart defaults live in [`crate::local::managed::process`] and are
//! re-exported here alongside Minecraft-specific RCON defaults.

use std::time::Duration;

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use super::properties::DEFAULT_RCON_PORT;
use crate::config::positive_duration;

pub use crate::local::managed::process::{
    DEFAULT_JAVA_CAPABILITY_PROBE_TIMEOUT, DEFAULT_JAVA_EXECUTABLE, JavaConfig as ServerJavaConfig,
    RestartDefaultsConfig,
};

pub const DEFAULT_RCON_TIMEOUT: Duration = Duration::from_secs(5);

/// Host default RCON port and exchange timeout (`[rcon]` in `backend/server.toml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RconDefaultsConfig {
    pub port: u16,
    #[serde(with = "positive_duration")]
    pub timeout: Duration,
}

impl Default for RconDefaultsConfig {
    fn default() -> Self {
        Self {
            port: DEFAULT_RCON_PORT,
            timeout: DEFAULT_RCON_TIMEOUT,
        }
    }
}

impl RconDefaultsConfig {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.port > 0, "server.rcon.port must be between 1 and 65535");
        ensure!(
            !self.timeout.is_zero(),
            "server.rcon.timeout must be positive"
        );
        Ok(())
    }
}
