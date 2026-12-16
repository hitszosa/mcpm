//! Single TOML codec and validated defaults for SSH link multiplexing (`frontend/link.toml`).
//!
//! `kacco-exec` never reads configuration files from disk itself; frontends and standalone CLI
//! entrypoints decode `LinkConfig` through this module and pass the resulting object in.

use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const DEFAULT_LINK_IDLE_TIMEOUT: Duration = Duration::from_secs(600);
pub const DEFAULT_LINK_LIST_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
pub const DEFAULT_WINDOWS_PIPE_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const DEFAULT_SSH_EXTRA_ARGS: [&str; 4] = ["-o", "RequestTTY=no", "-o", "BatchMode=yes"];
const MAX_DURATION: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// Complete SSH link configuration (`frontend/link.toml`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LinkConfig {
    pub link: LinkPolicyConfig,
    pub ipc: LinkIpcConfig,
    pub logging: LinkLoggingConfig,
}

impl LinkConfig {
    pub fn from_toml_str(input: &str) -> Result<Self> {
        let doc: Document =
            toml::from_str(input).context("invalid frontend/link.toml configuration")?;
        ensure!(
            doc.version == 1,
            "unsupported link.toml configuration version {}; expected 1",
            doc.version
        );
        let config = Self {
            link: doc.link,
            ipc: doc.ipc,
            logging: doc.logging,
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.link.idle_timeout <= MAX_DURATION,
            "link.idle_timeout exceeds maximum supported duration"
        );
        ensure!(
            self.link.idle_timeout.is_zero() || self.link.idle_timeout.as_secs() >= 1,
            "link.idle_timeout must be 0 or at least 1s"
        );
        ensure!(
            !self.link.list_probe_timeout.is_zero(),
            "link.list_probe_timeout must be positive"
        );
        ensure!(
            !self.ipc.windows_pipe_connect_timeout.is_zero(),
            "ipc.windows_pipe_connect_timeout must be positive"
        );
        validate_log_level(&self.logging.level)?;
        Ok(())
    }

    /// Idle timeout in whole seconds (`0` disables automatic idle exit).
    pub fn idle_timeout_secs(&self) -> u64 {
        self.link.idle_timeout.as_secs()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LinkPolicyConfig {
    #[serde(with = "duration_allow_zero")]
    pub idle_timeout: Duration,
    #[serde(with = "duration_positive")]
    pub list_probe_timeout: Duration,
    pub ssh_extra_args: Vec<String>,
}

impl Default for LinkPolicyConfig {
    fn default() -> Self {
        Self {
            idle_timeout: DEFAULT_LINK_IDLE_TIMEOUT,
            list_probe_timeout: DEFAULT_LINK_LIST_PROBE_TIMEOUT,
            ssh_extra_args: DEFAULT_SSH_EXTRA_ARGS
                .into_iter()
                .map(str::to_owned)
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LinkIpcConfig {
    #[serde(with = "duration_positive")]
    pub windows_pipe_connect_timeout: Duration,
}

impl Default for LinkIpcConfig {
    fn default() -> Self {
        Self {
            windows_pipe_connect_timeout: DEFAULT_WINDOWS_PIPE_CONNECT_TIMEOUT,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LinkLoggingConfig {
    pub level: String,
    pub ansi: bool,
}

impl Default for LinkLoggingConfig {
    fn default() -> Self {
        Self {
            level: "debug".to_owned(),
            ansi: false,
        }
    }
}

fn validate_log_level(level: &str) -> Result<()> {
    match level.trim().to_ascii_lowercase().as_str() {
        "off" | "error" | "warn" | "info" | "debug" | "trace" => Ok(()),
        other => bail!(
            "invalid link logging level {other:?}; expected off, error, warn, info, debug, or trace"
        ),
    }
}

fn parse_duration(input: &str) -> Result<Duration> {
    let trimmed = input.trim();
    ensure!(!trimmed.is_empty(), "duration string must not be empty");
    let bytes = trimmed.as_bytes();
    let mut index = 0;
    let mut total_ms: u128 = 0;
    while index < bytes.len() {
        let num_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        ensure!(
            index > num_start,
            "invalid duration {input:?}; expected segments like \"3s\", \"600s\", or \"10m\""
        );
        let value: u128 = trimmed[num_start..index]
            .parse()
            .with_context(|| format!("duration {input:?} is too large"))?;
        let unit_start = index;
        while index < bytes.len() && bytes[index].is_ascii_alphabetic() {
            index += 1;
        }
        let unit = &trimmed[unit_start..index];
        let unit_ms: u128 = match unit {
            "ms" => 1,
            "s" => 1_000,
            "m" => 60 * 1_000,
            "h" => 60 * 60 * 1_000,
            "d" => 24 * 60 * 60 * 1_000,
            _ => bail!("unknown duration unit {unit:?} in {input:?}; expected ms, s, m, h, or d"),
        };
        let segment = value
            .checked_mul(unit_ms)
            .with_context(|| format!("duration {input:?} is too large"))?;
        total_ms = total_ms
            .checked_add(segment)
            .with_context(|| format!("duration {input:?} is too large"))?;
    }
    let secs = u64::try_from(total_ms / 1_000)
        .with_context(|| format!("duration {input:?} is too large"))?;
    let millis = (total_ms % 1_000) as u32;
    let duration = Duration::new(secs, millis * 1_000_000);
    ensure!(duration <= MAX_DURATION, "duration {input:?} is too large");
    Ok(duration)
}

fn format_duration(duration: Duration) -> String {
    let total_ms = duration.as_millis();
    if total_ms == 0 {
        return "0s".to_owned();
    }
    if total_ms % 1_000 != 0 {
        return format!("{total_ms}ms");
    }
    format!("{}s", duration.as_secs())
}

mod duration_allow_zero {
    use super::*;

    pub fn serialize<S: Serializer>(value: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format_duration(*value))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Seconds(u64),
            Text(String),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Seconds(secs) => {
                let duration = Duration::from_secs(secs);
                if duration > MAX_DURATION {
                    return Err(serde::de::Error::custom(
                        "duration exceeds maximum supported duration (365d)",
                    ));
                }
                Ok(duration)
            }
            Raw::Text(raw) => parse_duration(&raw).map_err(serde::de::Error::custom),
        }
    }
}

mod duration_positive {
    use super::*;

    pub fn serialize<S: Serializer>(value: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format_duration(*value))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        let raw = String::deserialize(deserializer)?;
        let duration = parse_duration(&raw).map_err(serde::de::Error::custom)?;
        if duration.is_zero() {
            return Err(serde::de::Error::custom("duration must be greater than zero"));
        }
        Ok(duration)
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Document {
    version: u32,
    link: LinkPolicyConfig,
    ipc: LinkIpcConfig,
    logging: LinkLoggingConfig,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            version: 1,
            link: LinkPolicyConfig::default(),
            ipc: LinkIpcConfig::default(),
            logging: LinkLoggingConfig::default(),
        }
    }
}
