//! Single TOML codec for Host outbound Mod platform HTTP endpoints and timeouts (`backend/sources.toml`).

use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::config::{
    DEFAULT_USER_AGENT, ensure_version, option_positive_duration, positive_duration,
    validate_http_url,
};

pub const DEFAULT_HTTP_TIMEOUT: Duration = Duration::from_secs(30);
pub const DEFAULT_MODRINTH_ENDPOINT: &str = "https://api.modrinth.com/v2/";
pub const DEFAULT_MODRINTH_PROJECT_URL: &str = "https://modrinth.com/mod/";
pub const DEFAULT_CURSEFORGE_ENDPOINT: &str = "https://api.curseforge.com/v1/";
pub const DEFAULT_CURSEFORGE_PROXY_ENDPOINT: &str = "https://api.curse.tools/v1/cf/";

/// Outbound HTTP configuration for Mod platforms on a Host (`backend/sources.toml`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SourcesHttpConfig {
    pub http: SourcesHttpDefaults,
    pub modrinth: ModrinthEndpointConfig,
    pub curseforge: CurseForgeEndpointConfig,
}

impl SourcesHttpConfig {
    pub fn from_toml_str(input: &str) -> Result<Self> {
        let doc: Document =
            toml::from_str(input).context("invalid backend/sources.toml configuration")?;
        ensure_version(doc.version, 1, "sources.toml")?;
        let config = Self {
            http: doc.http,
            modrinth: doc.modrinth,
            curseforge: doc.curseforge,
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.http.timeout.is_zero(),
            "sources.http.timeout must be positive"
        );
        validate_http_url(&self.modrinth.endpoint, "modrinth.endpoint", true)?;
        validate_http_url(&self.modrinth.project_url, "modrinth.project_url", true)?;
        if let Some(timeout) = self.modrinth.timeout {
            ensure!(!timeout.is_zero(), "sources.modrinth.timeout must be positive");
        }
        validate_http_url(&self.curseforge.endpoint, "curseforge.endpoint", true)?;
        validate_http_url(
            &self.curseforge.proxy_endpoint,
            "curseforge.proxy_endpoint",
            true,
        )?;
        if let Some(timeout) = self.curseforge.timeout {
            ensure!(
                !timeout.is_zero(),
                "sources.curseforge.timeout must be positive"
            );
        }
        Ok(())
    }

    pub fn effective_user_agent(&self) -> &str {
        let trimmed = self.http.user_agent.trim();
        if trimmed.is_empty() {
            DEFAULT_USER_AGENT
        } else {
            trimmed
        }
    }

    pub fn modrinth_timeout(&self) -> Duration {
        self.modrinth.timeout.unwrap_or(self.http.timeout)
    }

    pub fn curseforge_timeout(&self) -> Duration {
        self.curseforge.timeout.unwrap_or(self.http.timeout)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SourcesHttpDefaults {
    #[serde(with = "positive_duration")]
    pub timeout: Duration,
    pub user_agent: String,
}

impl Default for SourcesHttpDefaults {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_HTTP_TIMEOUT,
            user_agent: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ModrinthEndpointConfig {
    pub endpoint: String,
    pub project_url: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "option_positive_duration"
    )]
    pub timeout: Option<Duration>,
}

impl Default for ModrinthEndpointConfig {
    fn default() -> Self {
        Self {
            endpoint: DEFAULT_MODRINTH_ENDPOINT.to_owned(),
            project_url: DEFAULT_MODRINTH_PROJECT_URL.to_owned(),
            timeout: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CurseForgeEndpointConfig {
    pub endpoint: String,
    pub proxy_endpoint: String,
    pub proxy_redirect_workaround: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "option_positive_duration"
    )]
    pub timeout: Option<Duration>,
}

impl Default for CurseForgeEndpointConfig {
    fn default() -> Self {
        Self {
            endpoint: DEFAULT_CURSEFORGE_ENDPOINT.to_owned(),
            proxy_endpoint: DEFAULT_CURSEFORGE_PROXY_ENDPOINT.to_owned(),
            proxy_redirect_workaround: true,
            timeout: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Document {
    version: u32,
    http: SourcesHttpDefaults,
    modrinth: ModrinthEndpointConfig,
    curseforge: CurseForgeEndpointConfig,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            version: 1,
            http: SourcesHttpDefaults::default(),
            modrinth: ModrinthEndpointConfig::default(),
            curseforge: CurseForgeEndpointConfig::default(),
        }
    }
}
