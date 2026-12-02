//! Single TOML codec for Host Server Shim timeouts, concurrency, and buffer quotas
//! (`backend/shim.toml`).

use std::time::Duration;

use anyhow::{Context, Result, ensure};
use mcpm_lib::config::{ByteSize, ensure_version, positive_duration};
use serde::{Deserialize, Serialize};

use crate::operations::server::shim::{MAX_LOG_BLOCK_BYTES, StatusInput};

pub(crate) const DEFAULT_PIPE_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
pub(crate) const DEFAULT_EVENTS_MAX_BYTES: usize = 8 * 1024 * 1024 + 64 * 1024;
pub(crate) const DEFAULT_EVENTS_MAX_ITEMS: usize = 128;
pub(crate) const DEFAULT_HISTORY_MAX_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const DEFAULT_HISTORY_MAX_RESPONSES: usize = 256;

/// Host Server Shim configuration (`backend/shim.toml`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShimConfig {
    pub timeouts: ShimTimeoutsConfig,
    pub runtime: ShimRuntimeConfig,
    pub limits: ShimLimitsConfig,
}

impl ShimConfig {
    pub fn from_toml_str(input: &str) -> Result<Self> {
        let doc: Document =
            toml::from_str(input).context("invalid backend/shim.toml configuration")?;
        ensure_version(doc.version, 1, "shim.toml")?;
        let config = Self {
            timeouts: doc.timeouts,
            runtime: doc.runtime,
            limits: doc.limits,
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        self.timeouts.validate()?;
        self.runtime.validate()?;
        self.limits.validate()?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShimTimeoutsConfig {
    #[serde(with = "positive_duration")]
    pub launch_ready: Duration,
    #[serde(with = "positive_duration")]
    pub connect: Duration,
    #[serde(with = "positive_duration")]
    pub request: Duration,
    #[serde(with = "positive_duration")]
    pub ipc_io: Duration,
    #[serde(with = "positive_duration")]
    pub drain_on_exit: Duration,
    #[serde(with = "positive_duration")]
    pub pipe_drain: Duration,
    #[serde(with = "positive_duration")]
    pub network_inspect: Duration,
}

impl Default for ShimTimeoutsConfig {
    fn default() -> Self {
        Self {
            launch_ready: Duration::from_secs(30),
            connect: Duration::from_secs(2),
            request: Duration::from_secs(15),
            ipc_io: Duration::from_secs(3),
            drain_on_exit: Duration::from_secs(2),
            pipe_drain: DEFAULT_PIPE_DRAIN_TIMEOUT,
            network_inspect: Duration::from_secs(2),
        }
    }
}

impl ShimTimeoutsConfig {
    pub fn validate(&self) -> Result<()> {
        for (name, value) in [
            ("launch_ready", self.launch_ready),
            ("connect", self.connect),
            ("request", self.request),
            ("ipc_io", self.ipc_io),
            ("drain_on_exit", self.drain_on_exit),
            ("pipe_drain", self.pipe_drain),
            ("network_inspect", self.network_inspect),
        ] {
            ensure!(!value.is_zero(), "shim.timeouts.{name} must be positive");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShimRuntimeConfig {
    pub max_concurrent_ipc: usize,
    #[serde(with = "positive_duration")]
    pub process_poll_interval: Duration,
    #[serde(with = "positive_duration")]
    pub rcon_probe_interval: Duration,
    #[serde(with = "positive_duration")]
    pub status_interval: Duration,
}

impl Default for ShimRuntimeConfig {
    fn default() -> Self {
        Self {
            max_concurrent_ipc: 64,
            process_poll_interval: Duration::from_millis(20),
            rcon_probe_interval: Duration::from_secs(1),
            status_interval: Duration::from_millis(StatusInput::DEFAULT_INTERVAL_MS),
        }
    }
}

impl ShimRuntimeConfig {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.max_concurrent_ipc >= 1,
            "shim.runtime.max_concurrent_ipc must be at least 1"
        );
        ensure!(
            !self.process_poll_interval.is_zero(),
            "shim.runtime.process_poll_interval must be positive"
        );
        ensure!(
            !self.rcon_probe_interval.is_zero(),
            "shim.runtime.rcon_probe_interval must be positive"
        );
        ensure!(
            !self.status_interval.is_zero(),
            "shim.runtime.status_interval must be positive"
        );
        Ok(())
    }

    pub fn default_status_interval_ms(&self) -> u64 {
        u64::try_from(self.status_interval.as_millis())
            .unwrap_or(u64::MAX)
            .clamp(100, 60_000)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShimLimitsConfig {
    pub log_bytes_per_source: ByteSize,
    pub events_max_bytes: ByteSize,
    pub events_max_items: usize,
    pub history_max_bytes: ByteSize,
    pub history_max_responses: usize,
}

impl Default for ShimLimitsConfig {
    fn default() -> Self {
        Self {
            log_bytes_per_source: ByteSize::new(MAX_LOG_BLOCK_BYTES as u64),
            events_max_bytes: ByteSize::new(DEFAULT_EVENTS_MAX_BYTES as u64),
            events_max_items: DEFAULT_EVENTS_MAX_ITEMS,
            history_max_bytes: ByteSize::new(DEFAULT_HISTORY_MAX_BYTES as u64),
            history_max_responses: DEFAULT_HISTORY_MAX_RESPONSES,
        }
    }
}

impl ShimLimitsConfig {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.log_bytes_per_source.as_u64() >= 1024,
            "shim.limits.log_bytes_per_source must be at least 1KiB"
        );
        let _ = self.log_bytes_per_source.as_usize()?;
        ensure!(
            self.events_max_bytes.as_u64() >= 1024,
            "shim.limits.events_max_bytes must be at least 1KiB"
        );
        let _ = self.events_max_bytes.as_usize()?;
        ensure!(
            self.events_max_items >= 1,
            "shim.limits.events_max_items must be at least 1"
        );
        ensure!(
            self.history_max_bytes.as_u64() >= 1024,
            "shim.limits.history_max_bytes must be at least 1KiB"
        );
        let _ = self.history_max_bytes.as_usize()?;
        ensure!(
            self.history_max_responses >= 1,
            "shim.limits.history_max_responses must be at least 1"
        );
        Ok(())
    }

    pub fn log_capacity_per_source(&self) -> usize {
        usize::try_from(self.log_bytes_per_source.as_u64()).unwrap_or(MAX_LOG_BLOCK_BYTES)
    }

    pub fn events_bytes(&self) -> usize {
        usize::try_from(self.events_max_bytes.as_u64()).unwrap_or(DEFAULT_EVENTS_MAX_BYTES)
    }

    pub fn history_bytes(&self) -> usize {
        usize::try_from(self.history_max_bytes.as_u64()).unwrap_or(DEFAULT_HISTORY_MAX_BYTES)
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Document {
    version: u32,
    timeouts: ShimTimeoutsConfig,
    runtime: ShimRuntimeConfig,
    limits: ShimLimitsConfig,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            version: 1,
            timeouts: ShimTimeoutsConfig::default(),
            runtime: ShimRuntimeConfig::default(),
            limits: ShimLimitsConfig::default(),
        }
    }
}
