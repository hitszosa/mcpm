//! Single TOML codec for mirror order, network timeouts, user-agent, and mirror tables.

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

/// Download policy configuration file schema (`backend/download.toml`, version 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DownloadPolicyConfig {
    #[serde(alias = "sources")]
    pub mirrors: Vec<String>,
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
            mirrors: vec!["bmclapi".into(), "mcim".into(), "official".into()],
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
        ensure_version(doc.version, 2, "download.toml")?;
        doc.policy.validate()?;
        Ok(doc.policy)
    }

    pub fn validate(&self) -> Result<()> {
        validate_mirrors(&self.mirrors)?;
        DownloadOptions {
            connect_timeout: self.connect_timeout,
            read_timeout: self.read_timeout,
        }
        .validate()
    }
}

fn validate_mirrors(mirrors: &[String]) -> Result<()> {
    let mut seen = HashSet::new();
    for mirror in mirrors {
        ensure!(
            !mirror.trim().is_empty(),
            "download source ID cannot be empty"
        );
        ensure!(seen.insert(mirror), "duplicate download source {mirror:?}");
    }
    Ok(())
}

/// Download settings; decoding never accesses the network or constructs sources.
/// Mirror lists replace defaults completely, including an explicitly empty list.
#[derive(Debug, Clone)]
pub struct DownloadConfig {
    mirrors: Vec<String>,
    options: DownloadOptions,
    /// Optional explicit user-agent configured in TOML (`download.toml`).
    user_agent: Option<String>,
    /// Caller-injected runtime default user-agent (never serialized to or read from TOML).
    default_user_agent: Option<String>,
    registry: MirrorsConfig,
}

impl DownloadConfig {
    pub fn new(mirrors: Vec<String>, options: DownloadOptions) -> Result<Self> {
        Self::from_parts(mirrors, options, None, MirrorsConfig::default())
    }

    pub fn from_parts(
        mirrors: Vec<String>,
        options: DownloadOptions,
        user_agent: Option<String>,
        registry: MirrorsConfig,
    ) -> Result<Self> {
        validate_mirrors(&mirrors)?;
        options.validate()?;
        registry.validate()?;
        let user_agent = normalize_user_agent(user_agent);
        Ok(Self {
            mirrors,
            options,
            user_agent,
            default_user_agent: None,
            registry,
        })
    }

    pub fn from_policy_and_mirrors(
        policy: DownloadPolicyConfig,
        registry: MirrorsConfig,
    ) -> Result<Self> {
        Self::from_parts(
            policy.mirrors,
            DownloadOptions {
                connect_timeout: policy.connect_timeout,
                read_timeout: policy.read_timeout,
            },
            Some(policy.user_agent),
            registry,
        )
    }

    /// Sets a caller-injected fallback HTTP `User-Agent` used when config leaves `user_agent` unset.
    /// This value is runtime-only and is never written to TOML configuration files.
    pub fn with_default_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.default_user_agent = normalize_user_agent(Some(user_agent.into()));
        self
    }

    /// Returns a copy with explicit mirror/timeout overrides applied on top of this base config.
    pub fn with_overrides(
        &self,
        mirrors: Option<Vec<String>>,
        options: Option<DownloadOptions>,
    ) -> Result<Self> {
        let mut next = Self::from_parts(
            mirrors.unwrap_or_else(|| self.mirrors.clone()),
            options.unwrap_or(self.options),
            self.user_agent.clone(),
            self.registry.clone(),
        )?;
        next.default_user_agent = self.default_user_agent.clone();
        Ok(next)
    }

    /// Configured download source / mirror identifiers in attempt order.
    pub fn mirrors(&self) -> &[String] {
        &self.mirrors
    }

    pub fn options(&self) -> DownloadOptions {
        self.options
    }

    /// Effective HTTP `User-Agent`: explicit config override takes precedence over caller default.
    pub fn user_agent(&self) -> Option<&str> {
        self.user_agent
            .as_deref()
            .or(self.default_user_agent.as_deref())
    }

    /// Mirror definitions and official upstream endpoint table.
    pub fn mirrors_config(&self) -> &MirrorsConfig {
        &self.registry
    }

    /// Canonical official upstream endpoints from the mirror registry.
    pub fn official(&self) -> &OfficialEndpoints {
        &self.registry.official
    }
}

fn normalize_user_agent(user_agent: Option<String>) -> Option<String> {
    user_agent.and_then(|ua| {
        let trimmed = ua.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}

impl Default for DownloadConfig {
    fn default() -> Self {
        let policy = DownloadPolicyConfig::default();
        Self {
            mirrors: policy.mirrors,
            options: DownloadOptions {
                connect_timeout: policy.connect_timeout,
                read_timeout: policy.read_timeout,
            },
            user_agent: None,
            default_user_agent: None,
            registry: MirrorsConfig::default(),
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
            document.mirrors,
            DownloadOptions {
                connect_timeout,
                read_timeout,
            },
            document.user_agent,
            document.mirrors_config.unwrap_or_default(),
        )
    }

    fn encode(&self) -> Result<Vec<u8>> {
        let millis = |duration: Duration| -> Result<u64> {
            u64::try_from(duration.as_millis())
                .context("download configuration timeout overflows u64 milliseconds")
        };
        let document = WireDocument {
            mirrors: self.mirrors.clone(),
            connect_timeout_seconds: self.options.connect_timeout.as_secs().max(1),
            read_timeout_seconds: self.options.read_timeout.as_secs().max(1),
            connect_timeout_ms: Some(millis(self.options.connect_timeout)?),
            read_timeout_ms: Some(millis(self.options.read_timeout)?),
            user_agent: self.user_agent.clone(),
            mirrors_config: (self.registry != MirrorsConfig::default())
                .then(|| self.registry.clone()),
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
            version: 2,
            policy: DownloadPolicyConfig::default(),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct WireDocument {
    #[serde(alias = "sources")]
    mirrors: Vec<String>,
    connect_timeout_seconds: u64,
    read_timeout_seconds: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    connect_timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    read_timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mirrors_config: Option<MirrorsConfig>,
}

impl Default for WireDocument {
    fn default() -> Self {
        let config = DownloadConfig::default();
        Self {
            mirrors: config.mirrors,
            connect_timeout_seconds: config.options.connect_timeout.as_secs(),
            read_timeout_seconds: config.options.read_timeout.as_secs(),
            connect_timeout_ms: None,
            read_timeout_ms: None,
            user_agent: None,
            mirrors_config: None,
        }
    }
}
