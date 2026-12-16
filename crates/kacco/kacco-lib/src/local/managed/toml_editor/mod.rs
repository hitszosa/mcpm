//! Lossless TOML Concrete Syntax Tree (CST) reader, type binder, mutator, and RFC 7396 JSON Merge
//! Patch engine built on `toml_edit`.
//!
//! Structural guarantees:
//! - Key path parsing uniquely delegates to `toml_edit::Key::parse`.
//! - Navigation and mutation use an explicit `TableCursor` (`Standard` vs `Inline`) to prevent
//!   `TableLike` inline-table panics and preserve user-authored standard tables, inline tables,
//!   dotted keys, alignment whitespace, and comments.
//! - Array `+=` / `-=` mutates elements directly without calling `Array::fmt()`, preserving
//!   multiline indentation and in-array comments.
//! - `unset` removes only the target key and empty implicit/dotted wrapper layers, never deleting
//!   explicit `[section]` headers.

// Imports

use anyhow::{Result, bail, ensure};
use serde_json::Value as JsonValue;
use toml_edit::DocumentMut;

use super::{
    config_doc::{ChangeRecord, ConfigMutation, GetEntry, ValueType},
    schema::ConfigSchema,
};

// Modules

pub mod file;

// Re-exported Modules

mod assign;
pub use assign::{AssignOp, Assignment, parse_assignment};

mod bind;
pub use bind::{BoundValue, bind_dynamic_value, bind_schema_value};

mod cursor;
pub use cursor::read_path_value;

mod path;
pub use path::{format_key_path, format_key_segment, normalize_key_path, parse_key_path};

mod project;
pub use project::{extract_show_document, item_to_json, item_value_type, value_type_of_value};

// Private Modules

mod patch;

/// Evaluates `config get` queries against a TOML document with optional shortcut normalization
/// and fallback `--default` value.
pub fn get_entries(
    doc: &DocumentMut,
    queries: &[String],
    default: Option<&str>,
    schema: Option<&ConfigSchema>,
) -> Result<Vec<GetEntry>> {
    ensure!(!queries.is_empty(), "at least one key is required");
    let mut entries = Vec::with_capacity(queries.len());
    for query in queries {
        let (segments, canonical) = normalize_key_path(query, schema)?;
        let seg_refs: Vec<&str> = segments.iter().map(String::as_str).collect();
        match read_path_value(doc, &seg_refs)? {
            Some((value_type, value)) => entries.push(GetEntry {
                query: query.clone(),
                key: canonical,
                value_type,
                value,
                default_used: false,
            }),
            None => {
                if let Some(fallback) = default {
                    entries.push(GetEntry {
                        query: query.clone(),
                        key: canonical,
                        value_type: ValueType::String,
                        value: JsonValue::String(fallback.to_owned()),
                        default_used: true,
                    });
                } else {
                    bail!("key {canonical:?} is not set");
                }
            }
        }
    }
    Ok(entries)
}

/// Applies an ordered batch of [`ConfigMutation`] operations in place on `doc`, returning every
/// effective [`ChangeRecord`].
pub fn apply_mutations(
    doc: &mut DocumentMut,
    mutations: &[ConfigMutation],
    schema: Option<&ConfigSchema>,
) -> Result<Vec<ChangeRecord>> {
    let mut changes = Vec::new();
    for mutation in mutations {
        match mutation {
            ConfigMutation::Set { expr, value_type } => {
                cursor::apply_set(doc, expr, *value_type, schema, &mut changes)?;
            }
            ConfigMutation::Unset { key } => {
                cursor::apply_unset(doc, key, schema, &mut changes)?;
            }
            ConfigMutation::Patch { patch } => {
                patch::apply_merge_patch(doc, patch, schema, &mut changes)?;
            }
        }
    }
    Ok(changes)
}

/// Collects every target key path touched by a batch of [`ConfigMutation`] operations (including
/// all recursive keys inside RFC 7396 [`ConfigMutation::Patch`] objects).
pub fn collect_mutation_paths(
    mutations: &[ConfigMutation],
    schema: Option<&ConfigSchema>,
) -> Result<Vec<Vec<String>>> {
    let mut paths = Vec::new();
    for mutation in mutations {
        match mutation {
            ConfigMutation::Set { expr, .. } => {
                let assignment = parse_assignment(expr)?;
                let (segments, _) = normalize_key_path(assignment.key, schema)?;
                paths.push(segments);
            }
            ConfigMutation::Unset { key } => {
                let (segments, _) = normalize_key_path(key, schema)?;
                paths.push(segments);
            }
            ConfigMutation::Patch { patch } => {
                let Some(obj) = patch.as_object() else {
                    bail!("JSON Merge Patch must be a JSON object");
                };
                patch::collect_patch_paths(&[], obj, &mut paths);
            }
        }
    }
    Ok(paths)
}

#[cfg(test)]
mod tests;
