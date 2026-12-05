//! Host-level default schemas for server Java resolution, RCON, and auto-restart policies.
//!
//! These structs are owned by `kacco-lib` as the single deserialization truth for `[java]`,
//! `[rcon]`, and `[restart]` inside `backend/server.toml`; `kacco-lib` never reads configuration
//! files from disk itself.

use std::time::Duration;

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use super::{
    properties::DEFAULT_RCON_PORT,
    restart::{
        DEFAULT_BACKOFF_INITIAL_DELAY, DEFAULT_BACKOFF_MAX_DELAY, DEFAULT_BACKOFF_MULTIPLIER,
        DEFAULT_BACKOFF_RESET_AFTER, DEFAULT_RESTART_DELAY, ExitMatcher, ExitMatchers,
        RestartAction, RestartMode, RestartPolicy, RestartRule, SimpleRule,
    },
};
use crate::config::{duration_string, positive_duration};

pub const DEFAULT_JAVA_EXECUTABLE: &str = "java";
pub const DEFAULT_JAVA_CAPABILITY_PROBE_TIMEOUT: Duration = Duration::from_secs(15);
pub const DEFAULT_RCON_TIMEOUT: Duration = Duration::from_secs(5);

/// Host default server Java runtime settings (`[java]` in `backend/server.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerJavaConfig {
    pub executable: String,
    #[serde(with = "positive_duration")]
    pub capability_probe_timeout: Duration,
}

impl Default for ServerJavaConfig {
    fn default() -> Self {
        Self {
            executable: DEFAULT_JAVA_EXECUTABLE.to_owned(),
            capability_probe_timeout: DEFAULT_JAVA_CAPABILITY_PROBE_TIMEOUT,
        }
    }
}

impl ServerJavaConfig {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.executable.trim().is_empty(),
            "server.java.executable must not be empty"
        );
        ensure!(
            !self.capability_probe_timeout.is_zero(),
            "server.java.capability_probe_timeout must be positive"
        );
        Ok(())
    }

    pub fn effective_executable<'a>(&'a self, configured: Option<&'a str>) -> &'a str {
        configured.unwrap_or(self.executable.as_str())
    }
}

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

/// Host default auto-restart backoff parameters and default `[[restart_on]]` rules for new servers
/// (`[restart]` in `backend/server.toml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RestartDefaultsConfig {
    #[serde(with = "duration_string")]
    pub default_delay: Duration,
    #[serde(with = "duration_string")]
    pub backoff_initial_delay: Duration,
    #[serde(with = "duration_string")]
    pub backoff_max_delay: Duration,
    pub backoff_multiplier: f64,
    #[serde(with = "positive_duration")]
    pub backoff_reset_after: Duration,
    pub default_on: Vec<RestartRule>,
}

impl Default for RestartDefaultsConfig {
    fn default() -> Self {
        Self {
            default_delay: DEFAULT_RESTART_DELAY,
            backoff_initial_delay: DEFAULT_BACKOFF_INITIAL_DELAY,
            backoff_max_delay: DEFAULT_BACKOFF_MAX_DELAY,
            backoff_multiplier: DEFAULT_BACKOFF_MULTIPLIER,
            backoff_reset_after: DEFAULT_BACKOFF_RESET_AFTER,
            default_on: vec![Self::default_watchdog_rule()],
        }
    }
}

impl RestartDefaultsConfig {
    /// Built-in `watchdog` rule active in newly generated `conf.toml` files by default.
    pub fn default_watchdog_rule() -> RestartRule {
        RestartRule {
            name: Some("watchdog".to_owned()),
            action: RestartAction::Restart,
            mode: RestartMode::Simple(SimpleRule {
                exit_type: ExitMatchers(vec![ExitMatcher::Watchdog]),
                exit_codes: Vec::new(),
                max_runs: Some(3),
                window: Some("30m".to_owned()),
                delay: Some("5s".to_owned()),
            }),
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.backoff_initial_delay <= self.backoff_max_delay,
            "server.restart.backoff_initial_delay ({:?}) must not exceed backoff_max_delay ({:?})",
            self.backoff_initial_delay,
            self.backoff_max_delay
        );
        ensure!(
            self.backoff_multiplier.is_finite() && self.backoff_multiplier >= 1.0,
            "server.restart.backoff_multiplier must be finite and at least 1.0"
        );
        ensure!(
            !self.backoff_reset_after.is_zero(),
            "server.restart.backoff_reset_after must be positive"
        );
        RestartPolicy {
            rules: self.default_on.clone(),
        }
        .validate_with_defaults(self)?;
        Ok(())
    }
}
