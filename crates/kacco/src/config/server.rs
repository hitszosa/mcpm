//! Single TOML codec for Host Minecraft server defaults (`backend/server.toml`).
//!
//! Composes `kacco-lib`'s `[java]`, `[rcon]`, and `[restart]` schemas without duplicating their
//! deserialization or validation logic.

use anyhow::{Context, Result, ensure};
use kacco_lib::{
    config::ensure_version,
    local::mc::server::{
        RconDefaultsConfig, RestartDefaultsConfig, ServerJavaConfig, VANILLA_SERVER_JAR,
    },
};
use serde::{Deserialize, Serialize};

use crate::operations::server::shim::Communication;

/// Host Minecraft server defaults (`backend/server.toml`).
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerBackendConfig {
    pub java: ServerJavaConfig,
    pub defaults: ServerDefaultsConfig,
    pub rcon: RconDefaultsConfig,
    pub restart: RestartDefaultsConfig,
}

impl ServerBackendConfig {
    pub fn from_toml_str(input: &str) -> Result<Self> {
        let doc: Document =
            toml::from_str(input).context("invalid backend/server.toml configuration")?;
        ensure_version(doc.version, 1, "server.toml")?;
        let config = Self {
            java: doc.java,
            defaults: doc.defaults,
            rcon: doc.rcon,
            restart: doc.restart,
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        self.java.validate()?;
        self.defaults.validate()?;
        self.rcon.validate()?;
        self.restart.validate()?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerDefaultsConfig {
    pub vanilla_jar: String,
    pub nogui: bool,
    pub communication: Communication,
    pub recognize_scripts_unix: Vec<String>,
    pub recognize_scripts_windows: Vec<String>,
    pub conf_template: String,
}

impl Default for ServerDefaultsConfig {
    fn default() -> Self {
        Self {
            vanilla_jar: VANILLA_SERVER_JAR.to_owned(),
            nogui: true,
            communication: Communication::Auto,
            recognize_scripts_unix: vec!["run.sh".to_owned(), "start.sh".to_owned()],
            recognize_scripts_windows: vec!["run.bat".to_owned(), "start.bat".to_owned()],
            conf_template: String::new(),
        }
    }
}

impl ServerDefaultsConfig {
    pub fn validate(&self) -> Result<()> {
        let jar = self.vanilla_jar.trim();
        ensure!(
            !jar.is_empty() && !jar.contains(['/', '\\']) && jar != "." && jar != "..",
            "server.defaults.vanilla_jar must be a simple filename: {:?}",
            self.vanilla_jar
        );
        for name in self
            .recognize_scripts_unix
            .iter()
            .chain(&self.recognize_scripts_windows)
        {
            ensure!(
                !name.trim().is_empty(),
                "server.defaults.recognize_scripts entries must not be empty"
            );
        }
        Ok(())
    }

    pub fn recognize_scripts_for_current_os(&self) -> &[String] {
        if cfg!(windows) {
            &self.recognize_scripts_windows
        } else {
            &self.recognize_scripts_unix
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Document {
    version: u32,
    java: ServerJavaConfig,
    defaults: ServerDefaultsConfig,
    rcon: RconDefaultsConfig,
    restart: RestartDefaultsConfig,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            version: 1,
            java: ServerJavaConfig::default(),
            defaults: ServerDefaultsConfig::default(),
            rcon: RconDefaultsConfig::default(),
            restart: RestartDefaultsConfig::default(),
        }
    }
}
