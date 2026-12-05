//! Single TOML codec for frontend server presentation and interactive UI defaults
//! (`frontend/server.toml`).

use std::time::Duration;

use anyhow::{Context, Result, ensure};
use kacco_lib::config::{ensure_version, positive_duration};
use serde::{Deserialize, Serialize};

pub(crate) const DEFAULT_LOG_LINES: usize = 100;
pub(crate) const DEFAULT_INPUT_HEIGHT: u16 = 4;
pub(crate) const DEFAULT_CONFIRM_WINDOW: Duration = Duration::from_secs(3);
pub(crate) const DEFAULT_SUGGESTIONS_LIMIT: usize = 5;

/// Frontend server UI defaults (`frontend/server.toml`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct FrontendServerConfig {
    pub(crate) logs: FrontendServerLogsConfig,
    pub(crate) attach: FrontendServerAttachConfig,
}

impl FrontendServerConfig {
    pub(crate) fn from_toml_str(input: &str) -> Result<Self> {
        let doc: Document =
            toml::from_str(input).context("invalid frontend/server.toml configuration")?;
        ensure_version(doc.version, 1, "server.toml")?;
        let config = Self {
            logs: doc.logs,
            attach: doc.attach,
        };
        config.validate()?;
        Ok(config)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.logs.default_lines >= 1,
            "server.logs.default_lines must be at least 1"
        );
        ensure!(
            self.attach.input_height >= 3,
            "server.attach.input_height must be at least 3"
        );
        ensure!(
            !self.attach.confirm_window.is_zero(),
            "server.attach.confirm_window must be positive"
        );
        ensure!(
            self.attach.suggestions_limit >= 1,
            "server.attach.suggestions_limit must be at least 1"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct FrontendServerLogsConfig {
    pub(crate) default_lines: usize,
}

impl Default for FrontendServerLogsConfig {
    fn default() -> Self {
        Self {
            default_lines: DEFAULT_LOG_LINES,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct FrontendServerAttachConfig {
    pub(crate) input_height: u16,
    #[serde(with = "positive_duration")]
    pub(crate) confirm_window: Duration,
    pub(crate) suggestions_limit: usize,
}

impl Default for FrontendServerAttachConfig {
    fn default() -> Self {
        Self {
            input_height: DEFAULT_INPUT_HEIGHT,
            confirm_window: DEFAULT_CONFIRM_WINDOW,
            suggestions_limit: DEFAULT_SUGGESTIONS_LIMIT,
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Document {
    version: u32,
    logs: FrontendServerLogsConfig,
    attach: FrontendServerAttachConfig,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            version: 1,
            logs: FrontendServerLogsConfig::default(),
            attach: FrontendServerAttachConfig::default(),
        }
    }
}
