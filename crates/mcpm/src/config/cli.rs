//! Single TOML codec for frontend CLI paths, logging, and output thresholds (`frontend/cli.toml`).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use kacco_lib::config::{ensure_version, expand_tilde};
use serde::{Deserialize, Serialize};

use crate::{logging::LogLevel, output::NonTtyFormat};

pub(crate) const DEFAULT_LOGS_DIR: &str = "~/.mcpm/logs";
pub(crate) const DEFAULT_CONFIRM_THRESHOLD: usize = 80;
pub(crate) const DEFAULT_CACHE_REFRESH_SHORT_THRESHOLD: usize = 3;

/// Frontend CLI configuration (`frontend/cli.toml`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct CliConfig {
    pub(crate) paths: CliPathsConfig,
    pub(crate) logging: CliLoggingConfig,
    pub(crate) output: CliOutputConfig,
}

impl CliConfig {
    pub(crate) fn from_toml_str(input: &str) -> Result<Self> {
        let doc: Document =
            toml::from_str(input).context("invalid frontend/cli.toml configuration")?;
        ensure_version(doc.version, 1, "cli.toml")?;
        let config = Self {
            paths: doc.paths,
            logging: doc.logging,
            output: doc.output,
        };
        config.validate()?;
        Ok(config)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            !self.paths.logs_dir.trim().is_empty(),
            "cli.paths.logs_dir must not be empty"
        );
        ensure!(
            self.output.confirm_threshold >= 1,
            "cli.output.confirm_threshold must be at least 1"
        );
        Ok(())
    }

    pub(crate) fn resolved_logs_dir(&self) -> Result<PathBuf> {
        expand_tilde(Path::new(self.paths.logs_dir.trim()))
            .context("failed to resolve cli.paths.logs_dir")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct CliPathsConfig {
    pub(crate) logs_dir: String,
}

impl Default for CliPathsConfig {
    fn default() -> Self {
        Self {
            logs_dir: DEFAULT_LOGS_DIR.to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct CliLoggingConfig {
    pub(crate) console_level: LogLevel,
    pub(crate) file_level: LogLevel,
    pub(crate) remote_logs: bool,
}

impl Default for CliLoggingConfig {
    fn default() -> Self {
        Self {
            console_level: LogLevel::Warn,
            file_level: LogLevel::Debug,
            remote_logs: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct CliOutputConfig {
    pub(crate) confirm_threshold: usize,
    pub(crate) cache_refresh_short_threshold: usize,
    pub(crate) non_tty_format: Option<NonTtyFormat>,
}

impl Default for CliOutputConfig {
    fn default() -> Self {
        Self {
            confirm_threshold: DEFAULT_CONFIRM_THRESHOLD,
            cache_refresh_short_threshold: DEFAULT_CACHE_REFRESH_SHORT_THRESHOLD,
            non_tty_format: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Document {
    version: u32,
    paths: CliPathsConfig,
    logging: CliLoggingConfig,
    output: CliOutputConfig,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            version: 1,
            paths: CliPathsConfig::default(),
            logging: CliLoggingConfig::default(),
            output: CliOutputConfig::default(),
        }
    }
}
