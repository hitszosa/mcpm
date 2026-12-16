//! Domain-neutral JVM and process configuration schema primitives shared across managed workspaces.

use std::{collections::BTreeMap, path::Path};

use anyhow::{Result, ensure};
use kacco_lib_macros::{ConfigFields, ConfigSchema};
use serde::{Deserialize, Serialize};

use crate::local::managed::schema::{
    FieldSchema, FieldType, ResolvedField, SchemaNode, join_schema_path,
};
pub use crate::local::java::command::JavaEntry;

/// Source platform; omission in hand-written configuration means the current platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ConfigSchema)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Unix,
    Windows,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::Unix
        }
    }
}

/// Explicit process environment overrides and workspace-root-relative working directory.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, ConfigSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Process {
    /// Working directory relative to the workspace root.
    pub working_directory: Option<String>,
    /// Environment variable overrides passed to the Java process.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub environment: BTreeMap<String, String>,
}

impl Process {
    /// Validates working directory relativity and environment key/value invariants.
    pub fn validate(&self, root_label: &str) -> Result<()> {
        if let Some(path) = &self.working_directory {
            nonempty(path, "process.workingDirectory")?;
            ensure!(
                !Path::new(path).is_absolute(),
                "workingDirectory must be relative to the {root_label} root"
            );
        }
        for (name, value) in &self.environment {
            nonempty(name, "environment key")?;
            ensure!(
                !name.contains('='),
                "environment key contains '=': {name:?}"
            );
            ensure!(!value.contains('\0'), "NUL in environment value for {name}");
        }
        Ok(())
    }
}

/// Ordered argv region; each string denotes exactly one argument.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, ConfigFields, ConfigSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Arguments {
    /// Additional ordered command-line arguments.
    #[serde(default)]
    pub extra_arguments: Vec<String>,
}

/// Java lookup is performed after applying the effective process environment.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, ConfigFields, ConfigSchema)]
#[serde(deny_unknown_fields)]
pub struct Java {
    /// Java executable used to launch the workspace.
    #[config(command = "java", command_short = 'j')]
    pub executable: Option<String>,
}

/// Supported garbage collector names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ConfigSchema)]
#[serde(rename_all = "lowercase")]
pub enum Collector {
    Serial,
    Parallel,
    G1,
    Zgc,
    Shenandoah,
    Epsilon,
}

impl Collector {
    pub const ALL: &[Self] = &[
        Self::Serial,
        Self::Parallel,
        Self::G1,
        Self::Zgc,
        Self::Shenandoah,
        Self::Epsilon,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Serial => "serial",
            Self::Parallel => "parallel",
            Self::G1 => "g1",
            Self::Zgc => "zgc",
            Self::Shenandoah => "shenandoah",
            Self::Epsilon => "epsilon",
        }
    }

    pub const fn flag(self) -> &'static str {
        match self {
            Self::Serial => "UseSerialGC",
            Self::Parallel => "UseParallelGC",
            Self::G1 => "UseG1GC",
            Self::Zgc => "UseZGC",
            Self::Shenandoah => "UseShenandoahGC",
            Self::Epsilon => "UseEpsilonGC",
        }
    }

    pub fn from_flag(flag: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|collector| collector.flag() == flag)
    }
}

impl super::overrides::Scalar for Collector {
    fn parse(raw: &str, shortcut: bool) -> Result<toml::Value> {
        super::overrides::parse_named_scalar(raw, shortcut)
    }

    fn decode(value: &toml::Value) -> Result<Self> {
        super::overrides::decode_named_scalar(value)
    }
}

/// Compile-time exhaustiveness guard ensuring [`SchemaNode`] for [`JavaEntry`] stays in sync
/// with `local::java::command::JavaEntry` without creating a reverse dependency from `local::java`.
const fn _assert_java_entry_exhaustive(entry: &JavaEntry) {
    match entry {
        JavaEntry::Class { main_class: _ } => {}
        JavaEntry::Jar { path: _ } => {}
        JavaEntry::Module {
            module: _,
            main_class: _,
        } => {}
    }
}

impl SchemaNode for JavaEntry {
    fn field_type() -> FieldType {
        FieldType::Table
    }

    fn is_container() -> bool {
        true
    }

    fn collect_fields(
        prefix: &str,
        _parent_doc: &str,
        parent_read_only: bool,
        out: &mut Vec<FieldSchema>,
    ) {
        let _ = _assert_java_entry_exhaustive;
        out.push(FieldSchema {
            path: join_schema_path(prefix, "type"),
            field_type: FieldType::Enum(&["class", "jar", "module"]),
            required: true,
            required_for: None,
            read_only: parent_read_only,
            shortcut: None,
            shortcut_short: None,
            available_for: None,
            description: "Java launcher entry kind (jar, class, or module).".to_owned(),
        });
        out.push(FieldSchema {
            path: join_schema_path(prefix, "path"),
            field_type: FieldType::String,
            required: true,
            required_for: None,
            read_only: parent_read_only,
            shortcut: None,
            shortcut_short: None,
            available_for: Some(vec!["jar".to_owned()]),
            description: "JAR path for jar entries.".to_owned(),
        });
        out.push(FieldSchema {
            path: join_schema_path(prefix, "mainClass"),
            field_type: FieldType::String,
            required: false,
            required_for: Some(vec!["class".to_owned()]),
            read_only: parent_read_only,
            shortcut: None,
            shortcut_short: None,
            available_for: Some(vec!["class".to_owned(), "module".to_owned()]),
            description: "Main class name (required for class, optional for module).".to_owned(),
        });
        out.push(FieldSchema {
            path: join_schema_path(prefix, "module"),
            field_type: FieldType::String,
            required: true,
            required_for: None,
            read_only: parent_read_only,
            shortcut: None,
            shortcut_short: None,
            available_for: Some(vec!["module".to_owned()]),
            description: "Java module name for module entries.".to_owned(),
        });
    }

    fn lookup_path(segments: &[&str]) -> Option<ResolvedField> {
        match segments {
            [] => Some(ResolvedField {
                field_type: FieldType::Table,
                read_only: false,
            }),
            ["type"] => Some(ResolvedField {
                field_type: FieldType::Enum(&["class", "jar", "module"]),
                read_only: false,
            }),
            ["path" | "mainClass" | "module"] => Some(ResolvedField {
                field_type: FieldType::String,
                read_only: false,
            }),
            _ => None,
        }
    }
}

/// Ensures a configuration string value is nonempty (after trimming) and contains no NUL byte.
pub fn nonempty(value: &str, field: &str) -> Result<()> {
    ensure!(
        !value.trim().is_empty() && !value.contains('\0'),
        "{field} must be nonempty and contain no NUL"
    );
    Ok(())
}

/// Ensures an isolated application argument list contains no NUL bytes.
pub fn validate_arguments(arguments: &[String]) -> Result<()> {
    ensure!(
        arguments.iter().all(|value| !value.contains('\0')),
        "NUL in application argument"
    );
    Ok(())
}

/// Ensures a structured JVM size or setting value contains no NUL byte.
pub fn validate_jvm_setting(value: &str, flag: &str) -> Result<()> {
    ensure!(!value.contains('\0'), "NUL in JVM setting {flag}");
    Ok(())
}
