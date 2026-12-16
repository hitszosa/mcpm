//! Wire request and response models for the `config.*` Host operations.

use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

pub use kacco_lib::local::managed::{
    config_doc::{
        ChangeOp, ChangeRecord, ConfigMutation, FlatEntry, GetEntry, ShowSection, ShowSectionEntry,
        ShowSectionKind, ValueType, ValueTypeHint,
    },
    schema::SchemaFieldInfo,
};

use crate::workspace::HostDomain;

/// Logical configuration target inside a Minecraft Server or Velocity Node workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfigTarget {
    /// `conf.toml` on Minecraft Server, `node.toml` on Velocity Node.
    Conf,
    /// `launch.toml` (Minecraft Server only).
    Launch,
    /// `server.properties` (Minecraft Server only).
    Server,
    /// `velocity.toml` (Velocity Node only).
    Velocity,
}

impl ConfigTarget {
    /// Canonical lowercase wire label for this target.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Conf => "conf",
            Self::Launch => "launch",
            Self::Server => "server",
            Self::Velocity => "velocity",
        }
    }

    /// Validates that this configuration target is supported by `domain`.
    pub fn validate_for_domain(self, domain: HostDomain) -> Result<()> {
        super::ResolvedConfigTarget::resolve(domain, self).map(|_| ())
    }

    /// Returns `true` when explicit `--type <TYPE>` hints are meaningful for this target
    /// (`server.properties` values are always strings).
    pub const fn supports_explicit_value_type(self) -> bool {
        !matches!(self, Self::Server)
    }
}

/// Request payload for `config.show`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShowInput {
    pub server: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    pub target: ConfigTarget,
    #[serde(default)]
    pub raw_file: bool,
    #[serde(default)]
    pub show_secrets: bool,
}

/// Response payload for `config.show`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShowOutput {
    pub domain: HostDomain,
    pub target: ConfigTarget,
    pub file: PathBuf,
    pub filename: String,
    pub data: JsonValue,
    pub sections: Vec<ShowSection>,
    pub entries: Vec<FlatEntry>,
    pub raw: Option<String>,
    pub secrets_redacted: Vec<String>,
}

/// Request payload for `config.get`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetInput {
    pub server: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    pub target: ConfigTarget,
    pub keys: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

/// Response payload for `config.get`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetOutput {
    pub domain: HostDomain,
    pub target: ConfigTarget,
    pub file: PathBuf,
    pub entries: Vec<GetEntry>,
}

/// Request payload for `config.path`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathInput {
    pub server: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    pub target: ConfigTarget,
}

/// Response payload for `config.path`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathOutput {
    pub domain: HostDomain,
    pub target: ConfigTarget,
    pub file: PathBuf,
    pub exists: bool,
}

/// Request payload for `config.mutate`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MutateInput {
    pub server: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    pub target: ConfigTarget,
    pub mutations: Vec<ConfigMutation>,
    #[serde(default)]
    pub create: bool,
    #[serde(default)]
    pub force: bool,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub show_secrets: bool,
}

/// Response payload for `config.mutate`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MutateOutput {
    pub domain: HostDomain,
    pub target: ConfigTarget,
    pub file: PathBuf,
    pub filename: String,
    pub created: bool,
    pub changed: bool,
    pub dry_run: bool,
    pub running: bool,
    pub changes: Vec<ChangeRecord>,
    pub warnings: Vec<String>,
}

/// Request payload for `config.validate`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidateInput {
    pub server: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<ConfigTarget>,
    #[serde(default)]
    pub all: bool,
}

/// Validation result for a single configuration file in [`ValidateOutput`].
///
/// `file` and `exists` are `None` when a dependent file's physical location could not be resolved
/// (for example, because `launch.toml` or `node.toml` failed to parse).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidatedFile {
    pub target: ConfigTarget,
    pub filename: String,
    pub file: Option<PathBuf>,
    pub exists: Option<bool>,
    pub valid: bool,
    pub errors: Vec<String>,
}

/// Response payload for `config.validate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidateOutput {
    pub domain: HostDomain,
    pub valid: bool,
    pub files: Vec<ValidatedFile>,
}

/// Request payload for `config.schema`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchemaInput {
    pub server: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    pub target: ConfigTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
}

/// Response payload for `config.schema`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaOutput {
    pub domain: HostDomain,
    pub target: ConfigTarget,
    pub file: PathBuf,
    pub filename: String,
    pub strict: bool,
    pub fields: Vec<SchemaFieldInfo>,
}
