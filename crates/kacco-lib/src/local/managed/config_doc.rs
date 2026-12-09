//! Format-agnostic configuration inspection, mutation, and validation DTOs shared across TOML
//! (`conf.toml`, `launch.toml`, `node.toml`, `velocity.toml`) and Java Properties
//! (`server.properties`).

// Imports

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

/// Closed set of configuration value types exposed across `show`, `get`, and `tsv` outputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    String,
    Integer,
    Float,
    Boolean,
    Datetime,
    Array,
    Table,
    ArrayOfTables,
}

impl ValueType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Integer => "integer",
            Self::Float => "float",
            Self::Boolean => "boolean",
            Self::Datetime => "datetime",
            Self::Array => "array",
            Self::Table => "table",
            Self::ArrayOfTables => "array_of_tables",
        }
    }
}

/// Optional explicit value type override for `config set --type <TYPE>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValueTypeHint {
    #[default]
    Auto,
    String,
    Int,
    Float,
    Bool,
    Toml,
    Json,
}

/// Ordered mutation step applied atomically to a configuration document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConfigMutation {
    Set {
        expr: String,
        #[serde(default)]
        value_type: ValueTypeHint,
    },
    Unset {
        key: String,
    },
    Patch {
        patch: JsonValue,
    },
}

/// Change operation kind reported in mutation output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeOp {
    Set,
    Unset,
}

/// Single key-level change recorded during a config mutation transaction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeRecord {
    pub key: String,
    pub op: ChangeOp,
    pub before: Option<JsonValue>,
    pub after: Option<JsonValue>,
    pub redacted: bool,
}

/// Unified outcome of mutating any managed or external configuration file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigMutateResult {
    pub file: PathBuf,
    pub created: bool,
    pub changed: bool,
    pub changes: Vec<ChangeRecord>,
    pub warnings: Vec<String>,
}

/// Section header kind for ordered `show --console` rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShowSectionKind {
    Root,
    Table,
    ArrayOfTables,
}

/// Single key-value entry inside a [`ShowSection`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShowSectionEntry {
    pub key: String,
    pub display_key: String,
    pub value_type: ValueType,
    pub value: JsonValue,
    /// Format-neutral literal representation emitted in `show --console` (e.g. clean TOML literal
    /// or escaped string literal).
    pub formatted_value: String,
    pub redacted: bool,
}

/// Ordered section extracted from a configuration file for `show --console`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShowSection {
    pub kind: ShowSectionKind,
    pub header: Option<String>,
    pub entries: Vec<ShowSectionEntry>,
}

/// Ordered flat leaf entry extracted for `show --tsv`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlatEntry {
    pub key: String,
    pub value_type: ValueType,
    pub value: JsonValue,
    pub tsv_value: String,
    pub redacted: bool,
}

/// Complete read-only projection of a configuration file backing `show` across all output modes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShowDocument {
    pub data: JsonValue,
    pub sections: Vec<ShowSection>,
    pub entries: Vec<FlatEntry>,
    pub raw: Option<String>,
    pub secrets_redacted: Vec<String>,
}

/// Single query outcome returned by `config get`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GetEntry {
    pub query: String,
    pub key: String,
    pub value_type: ValueType,
    pub value: JsonValue,
    pub default_used: bool,
}

/// Outcome of validating a single configuration file.
///
/// `exists` is `None` when the file's physical path could not be resolved (for example, because a
/// parent config file declaring `process.workingDirectory` failed to parse).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileValidation {
    pub exists: Option<bool>,
    pub valid: bool,
    pub errors: Vec<String>,
}
