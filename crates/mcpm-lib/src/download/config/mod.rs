//! Single TOML codec for download-source order, network timeouts, user-agent, and mirror tables.

use std::{collections::HashSet, time::Duration};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use super::DownloadOptions;
use crate::{
    config::{ensure_version, positive_duration},
    local::codec::Codec,
};

mod endpoints;
pub use endpoints::OfficialEndpoints;
mod mirrors;
pub use mirrors::{MirrorCatalogConfig, MirrorDefinition, MirrorsConfig};

/// Download policy configuration file schema (`backend/download.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DownloadPolicyConfig {
    pub sources: Vec<String>,
    #[serde(with = "positive_duration")]
    pub connect_timeout: Duration,
    #[serde(with = "positive_duration")]
    pub read_timeout: Duration,
    pub user_agent: String,
}

impl Default for DownloadPolicyConfig {
    fn default() -> Self {
        let options = DownloadOptions::default();
        Self {
            sources: vec!["bmclapi".into(), "official".into()],
            connect_timeout: options.connect_timeout,
            read_timeout: options.read_timeout,
            user_agent: String::new(),
        }
    }
}

impl DownloadPolicyConfig {
    pub fn from_toml_str(input: &str) -> Result<Self> {
        let doc: PolicyFileDocument =
            toml::from_str(input).context("invalid download.toml configuration")?;
        ensure_version(doc.version, 1, "download.toml")?;
        doc.policy.validate()?;
        Ok(doc.policy)
    }

    pub fn validate(&self) -> Result<()> {
        validate_sources(&self.sources)?;
        DownloadOptions {
            connect_timeout: self.connect_timeout,
            read_timeout: self.read_timeout,
        }
        .validate()
    }
}

fn validate_sources(sources: &[String]) -> Result<()> {
    let mut seen = HashSet::new();
    for source in sources {
        ensure!(
            !source.trim().is_empty(),
            "download source ID cannot be empty"
        );
        ensure!(seen.insert(source), "duplicate download source {source:?}");
    }
    Ok(())
}

/// Download settings; decoding never accesses the network or constructs sources.
/// Source lists replace defaults completely, including an explicitly empty list.
#[derive(Debug, Clone)]
pub struct DownloadConfig {
    sources: Vec<String>,
    options: DownloadOptions,
    user_agent: Option<String>,
    mirrors: MirrorsConfig,
}

impl DownloadConfig {
    pub fn new(sources: Vec<String>, options: DownloadOptions) -> Result<Self> {
        Self::from_parts(sources, options, None, MirrorsConfig::default())
    }

    pub fn from_parts(
        sources: Vec<String>,
        options: DownloadOptions,
        user_agent: Option<String>,
        mirrors: MirrorsConfig,
    ) -> Result<Self> {
        validate_sources(&sources)?;
        options.validate()?;
        mirrors.validate()?;
        let user_agent = user_agent.and_then(|ua| {
            let trimmed = ua.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        });
        Ok(Self {
            sources,
            options,
            user_agent,
            mirrors,
        })
    }

    pub fn from_policy_and_mirrors(
        policy: DownloadPolicyConfig,
        mirrors: MirrorsConfig,
    ) -> Result<Self> {
        Self::from_parts(
            policy.sources,
            DownloadOptions {
                connect_timeout: policy.connect_timeout,
                read_timeout: policy.read_timeout,
            },
            Some(policy.user_agent),
            mirrors,
        )
    }

    /// Returns a copy with explicit CLI source/timeout overrides applied on top of this base config.
    pub fn with_overrides(
        &self,
        sources: Option<Vec<String>>,
        options: Option<DownloadOptions>,
    ) -> Result<Self> {
        Self::from_parts(
            sources.unwrap_or_else(|| self.sources.clone()),
            options.unwrap_or(self.options),
            self.user_agent.clone(),
            self.mirrors.clone(),
        )
    }

    pub fn sources(&self) -> &[String] {
        &self.sources
    }

    pub fn options(&self) -> DownloadOptions {
        self.options
    }

    pub fn user_agent(&self) -> Option<&str> {
        self.user_agent.as_deref()
    }

    pub fn mirrors(&self) -> &MirrorsConfig {
        &self.mirrors
    }
}

impl Default for DownloadConfig {
    fn default() -> Self {
        let policy = DownloadPolicyConfig::default();
        Self {
            sources: policy.sources,
            options: DownloadOptions {
                connect_timeout: policy.connect_timeout,
                read_timeout: policy.read_timeout,
            },
            user_agent: None,
            mirrors: MirrorsConfig::default(),
        }
    }
}

impl Codec for DownloadConfig {
    fn decode(bytes: &[u8]) -> Result<Self> {
        let document: WireDocument = toml::from_str(
            std::str::from_utf8(bytes).context("download configuration is not UTF-8")?,
        )
        .context("invalid download configuration TOML")?;
        let connect_timeout = match document.connect_timeout_ms {
            Some(ms) => Duration::from_millis(ms),
            None => Duration::from_secs(document.connect_timeout_seconds),
        };
        let read_timeout = match document.read_timeout_ms {
            Some(ms) => Duration::from_millis(ms),
            None => Duration::from_secs(document.read_timeout_seconds),
        };
        Self::from_parts(
            document.sources,
            DownloadOptions {
                connect_timeout,
                read_timeout,
            },
            document.user_agent,
            document.mirrors.unwrap_or_default(),
        )
    }

    fn encode(&self) -> Result<Vec<u8>> {
        let millis = |duration: Duration| -> Result<u64> {
            u64::try_from(duration.as_millis())
                .context("download configuration timeout overflows u64 milliseconds")
        };
        let document = WireDocument {
            sources: self.sources.clone(),
            connect_timeout_seconds: self.options.connect_timeout.as_secs().max(1),
            read_timeout_seconds: self.options.read_timeout.as_secs().max(1),
            connect_timeout_ms: Some(millis(self.options.connect_timeout)?),
            read_timeout_ms: Some(millis(self.options.read_timeout)?),
            user_agent: self.user_agent.clone(),
            mirrors: (self.mirrors != MirrorsConfig::default()).then(|| self.mirrors.clone()),
        };
        Ok(toml::to_string_pretty(&document)?.into_bytes())
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct PolicyFileDocument {
    version: u32,
    policy: DownloadPolicyConfig,
}

impl Default for PolicyFileDocument {
    fn default() -> Self {
        Self {
            version: 1,
            policy: DownloadPolicyConfig::default(),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct WireDocument {
    sources: Vec<String>,
    connect_timeout_seconds: u64,
    read_timeout_seconds: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    connect_timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    read_timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mirrors: Option<MirrorsConfig>,
}

impl Default for WireDocument {
    fn default() -> Self {
        let config = DownloadConfig::default();
        Self {
            sources: config.sources,
            connect_timeout_seconds: config.options.connect_timeout.as_secs(),
            read_timeout_seconds: config.options.read_timeout.as_secs(),
            connect_timeout_ms: None,
            read_timeout_ms: None,
            user_agent: None,
            mirrors: None,
        }
    }
}
