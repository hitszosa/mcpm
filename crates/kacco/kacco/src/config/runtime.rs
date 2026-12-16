//! Single TOML codec for Host execution concurrency and daemon logging (`backend/runtime.toml`).

use std::num::NonZeroUsize;

use anyhow::{Context, Result, bail, ensure};
use kacco_lib::config::ensure_version;
use serde::{Deserialize, Serialize};

pub const DEFAULT_PARALLELISM: usize = 10;

/// Host general runtime settings (`backend/runtime.toml`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuntimeConfig {
    pub execution: RuntimeExecutionConfig,
    pub logging: RuntimeLoggingConfig,
}

impl RuntimeConfig {
    pub fn from_toml_str(input: &str) -> Result<Self> {
        let doc: Document =
            toml::from_str(input).context("invalid backend/runtime.toml configuration")?;
        ensure_version(doc.version, 1, "runtime.toml")?;
        let config = Self {
            execution: doc.execution,
            logging: doc.logging,
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.execution.parallelism >= 1,
            "runtime.execution.parallelism must be at least 1"
        );
        validate_log_level(&self.logging.serve_level)?;
        Ok(())
    }

    pub fn default_parallelism(&self) -> NonZeroUsize {
        NonZeroUsize::new(self.execution.parallelism.max(1)).expect("at least 1")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuntimeExecutionConfig {
    pub parallelism: usize,
}

impl Default for RuntimeExecutionConfig {
    fn default() -> Self {
        Self {
            parallelism: DEFAULT_PARALLELISM,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuntimeLoggingConfig {
    pub serve_level: String,
    pub ansi: bool,
}

impl Default for RuntimeLoggingConfig {
    fn default() -> Self {
        Self {
            serve_level: "debug".to_owned(),
            ansi: false,
        }
    }
}

fn validate_log_level(level: &str) -> Result<()> {
    match level.trim().to_ascii_lowercase().as_str() {
        "off" | "error" | "warn" | "info" | "debug" | "trace" => Ok(()),
        other => bail!(
            "invalid runtime.logging.serve_level {other:?}; expected off, error, warn, info, debug, or trace"
        ),
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Document {
    version: u32,
    execution: RuntimeExecutionConfig,
    logging: RuntimeLoggingConfig,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            version: 1,
            execution: RuntimeExecutionConfig::default(),
            logging: RuntimeLoggingConfig::default(),
        }
    }
}
