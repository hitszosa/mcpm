//! Co-located configuration schema for Velocity `node.toml`, including domain-specific
//! [`SchemaNode`] implementations for `[cluster]` types and Velocity-restricted `[[restart_on]]`
//! exit matchers.

// Imports

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::local::managed::{
    restart::schema::{
        bind_exit_matchers_auto, decode_exit_matchers_value, restrict_exit_matchers,
    },
    schema::{
        ConfigSchema, CustomFieldType, FieldSchema, FieldType, ResolvedField, SchemaNode,
        parse_cli_toml_value,
    },
};

use super::{
    ClusterPortPolicy, ClusterServerEntry, ExternalClusterServer, ManagedClusterServer,
    NODE_ALLOWED_EXIT_MATCHER_NAMES, NODE_ALLOWED_EXIT_MATCHERS, NodeConfig,
};

/// Returns the strict schema derived from [`NodeConfig`] (`node.toml`), with
/// `restart_on[].exit_type` restricted to Velocity-supported matchers.
pub fn node_schema() -> ConfigSchema {
    let mut schema = ConfigSchema::of::<NodeConfig>();
    restrict_exit_matchers(&mut schema.fields, "restart_on", &NODE_EXIT_MATCHERS_FIELD_TYPE);
    schema
}

/// Schema descriptor for [`ClusterPortPolicy`], delegating validation directly to
/// [`ClusterPortPolicy`]'s sole Serde [`Deserialize`] implementation.
pub const CLUSTER_PORT_POLICY_FIELD_TYPE: CustomFieldType = CustomFieldType {
    name: "port_policy",
    enum_values: None,
    bind_auto: bind_port_policy_auto,
    validate_value: validate_port_policy_value,
};

impl SchemaNode for ClusterPortPolicy {
    fn field_type() -> FieldType {
        FieldType::Custom(&CLUSTER_PORT_POLICY_FIELD_TYPE)
    }
}

/// Compile-time exhaustiveness guard ensuring [`ClusterServerEntry`]'s schema stays in sync with
/// all enum variants.
const fn _assert_cluster_server_entry_exhaustive(entry: &ClusterServerEntry) {
    match entry {
        ClusterServerEntry::Managed(_) | ClusterServerEntry::External(_) => {}
    }
}

impl SchemaNode for ClusterServerEntry {
    fn field_type() -> FieldType {
        FieldType::Table
    }

    fn is_container() -> bool {
        true
    }

    fn collect_fields(
        prefix: &str,
        parent_doc: &str,
        parent_read_only: bool,
        out: &mut Vec<FieldSchema>,
    ) {
        let _ = _assert_cluster_server_entry_exhaustive;

        let managed_start = out.len();
        ManagedClusterServer::collect_fields(prefix, parent_doc, parent_read_only, out);
        for field in &mut out[managed_start..] {
            field.available_for = Some(vec!["managed".to_owned()]);
        }

        let external_start = out.len();
        ExternalClusterServer::collect_fields(prefix, parent_doc, parent_read_only, out);
        for field in &mut out[external_start..] {
            field.available_for = Some(vec!["external".to_owned()]);
        }
    }

    fn lookup_path(segments: &[&str]) -> Option<ResolvedField> {
        if segments.is_empty() {
            return Some(ResolvedField {
                field_type: FieldType::Table,
                read_only: false,
            });
        }
        ManagedClusterServer::lookup_path(segments)
            .or_else(|| ExternalClusterServer::lookup_path(segments))
    }
}

const NODE_EXIT_MATCHERS_FIELD_TYPE: CustomFieldType = CustomFieldType {
    name: "exit_matchers",
    enum_values: Some(NODE_ALLOWED_EXIT_MATCHER_NAMES),
    bind_auto: bind_exit_matchers_auto,
    validate_value: validate_node_exit_matchers_value,
};

fn bind_port_policy_auto(raw: &str) -> Result<toml::Value> {
    let trimmed = raw.trim();
    // Preserve explicit TOML quotes as strings so e.g. `"25565"` fails consistently with `--type toml`.
    if trimmed.starts_with(['"', '\'']) {
        return parse_cli_toml_value(trimmed);
    }
    if !trimmed.is_empty()
        && trimmed.bytes().all(|b| b.is_ascii_digit())
        && let Ok(port) = trimmed.parse::<i64>()
    {
        return Ok(toml::Value::Integer(port));
    }
    Ok(toml::Value::String(raw.to_owned()))
}

fn validate_port_policy_value(value: &toml::Value) -> Result<()> {
    ClusterPortPolicy::deserialize(value.clone())
        .context("expected \"inherit\", \"auto\", or a port integer in 1..=65535")?;
    Ok(())
}

fn validate_node_exit_matchers_value(value: &toml::Value) -> Result<()> {
    let parsed = decode_exit_matchers_value(value)?;
    for matcher in parsed.0 {
        if !NODE_ALLOWED_EXIT_MATCHERS.contains(&matcher) {
            bail!(
                "exit_type {:?} is not supported for Velocity nodes (valid matchers: {})",
                matcher.as_str(),
                NODE_ALLOWED_EXIT_MATCHER_NAMES.join(", ")
            );
        }
    }
    Ok(())
}
