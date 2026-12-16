//! Single TOML codec for local Minecraft client launcher and integrity-check defaults
//! (`frontend/client.toml`).

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use super::{
    CheckOptionValue, CheckOptions,
    launch::{JavaVersionCheck, LauncherInfo},
};
use crate::config::{ensure_version, validate_http_url};

pub const DEFAULT_CLIENT_JAVA: &str = "java";
pub const DEFAULT_CLIENT_USERNAME: &str = "Player";
pub const DEFAULT_CLIENT_LAUNCHER_NAME: &str = "kacco";
pub const DEFAULT_CLIENT_LIBRARIES_URL: &str = "https://libraries.minecraft.net";

/// Local Minecraft client configuration (`frontend/client.toml`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClientConfig {
    pub java: ClientJavaConfig,
    pub launch: ClientLaunchConfig,
    pub check: CheckOptions,
}

impl ClientConfig {
    pub fn from_toml_str(input: &str) -> Result<Self> {
        let doc: Document =
            toml::from_str(input).context("invalid frontend/client.toml configuration")?;
        ensure_version(doc.version, 1, "client.toml")?;
        let config = Self {
            java: doc.java,
            launch: doc.launch,
            check: doc.check,
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.java.executable.trim().is_empty(),
            "client.java.executable must not be empty"
        );
        ensure!(
            !self.launch.username.trim().is_empty(),
            "client.launch.username must not be empty"
        );
        ensure!(
            !self.launch.launcher_name.trim().is_empty(),
            "client.launch.launcher_name must not be empty"
        );
        validate_http_url(&self.launch.libraries_url, "client.launch.libraries_url", false)?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClientJavaConfig {
    pub executable: String,
    pub version_check: ClientJavaVersionCheck,
}

impl Default for ClientJavaConfig {
    fn default() -> Self {
        Self {
            executable: DEFAULT_CLIENT_JAVA.to_owned(),
            version_check: ClientJavaVersionCheck::Minimum,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientJavaVersionCheck {
    #[default]
    Minimum,
    Exact,
    #[serde(alias = "skip")]
    None,
}

impl From<ClientJavaVersionCheck> for JavaVersionCheck {
    fn from(value: ClientJavaVersionCheck) -> Self {
        match value {
            ClientJavaVersionCheck::Minimum => Self::AtLeastManifest,
            ClientJavaVersionCheck::Exact => Self::ExactManifest,
            ClientJavaVersionCheck::None => Self::Skip,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientVerifyPolicy {
    #[default]
    #[serde(alias = "skip")]
    None,
    Default,
    #[serde(alias = "shallow")]
    Size,
    #[serde(alias = "strict")]
    Hash,
}

impl ClientVerifyPolicy {
    pub fn into_check_options(self, default_checks: CheckOptions) -> Option<CheckOptions> {
        let mode = match self {
            Self::None => return None,
            Self::Default => return Some(default_checks),
            Self::Size => CheckOptionValue::Size,
            Self::Hash => CheckOptionValue::Hash,
        };
        Some(CheckOptions {
            libraries: mode,
            assets: mode,
            asset_index: mode,
            version_jar: mode,
            logging: mode,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClientLaunchConfig {
    pub username: String,
    pub verify: ClientVerifyPolicy,
    pub launcher_name: String,
    pub launcher_version: String,
    pub libraries_url: String,
}

impl Default for ClientLaunchConfig {
    fn default() -> Self {
        Self {
            username: DEFAULT_CLIENT_USERNAME.to_owned(),
            verify: ClientVerifyPolicy::None,
            launcher_name: crate::config::layout::current().app_name().to_owned(),
            launcher_version: String::new(),
            libraries_url: DEFAULT_CLIENT_LIBRARIES_URL.to_owned(),
        }
    }
}

impl ClientLaunchConfig {
    pub fn launcher_info(&self) -> LauncherInfo {
        let defaults = LauncherInfo::default();
        let name = self.launcher_name.trim();
        let version = self.launcher_version.trim();
        LauncherInfo {
            name: if name.is_empty() {
                defaults.name
            } else {
                name.to_owned()
            },
            version: if version.is_empty() {
                defaults.version
            } else {
                version.to_owned()
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Document {
    version: u32,
    java: ClientJavaConfig,
    launch: ClientLaunchConfig,
    check: CheckOptions,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            version: 1,
            java: ClientJavaConfig::default(),
            launch: ClientLaunchConfig::default(),
            check: CheckOptions::default(),
        }
    }
}
