//! RFC 7396 JSON Merge Patch application and affected-path collection on a lossless TOML CST.

// Imports

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Map as JsonMap, Value as JsonValue};
use toml_edit::{DocumentMut, InlineTable, Item, Table, Value};

use super::{
    super::{
        config_doc::{ChangeOp, ChangeRecord},
        schema::{ConfigSchema, FieldType},
    },
    assign::AssignOp,
    bind::{bind_json_dynamic, bind_json_to_schema},
    cursor::{TableCursor, apply_bound_at_cursor, insert_inline_tidy},
    path::format_key_path,
};

pub(super) fn apply_merge_patch(
    doc: &mut DocumentMut,
    patch: &JsonValue,
    schema: Option<&ConfigSchema>,
    changes: &mut Vec<ChangeRecord>,
) -> Result<()> {
    let Some(map) = patch.as_object() else {
        bail!("JSON Merge Patch root must be a JSON object");
    };
    let mut cursor = TableCursor::Standard(doc.as_table_mut());
    apply_patch_object(&mut cursor, &[], map, schema, changes)
}

pub(super) fn collect_patch_paths(
    prefix: &[String],
    map: &JsonMap<String, JsonValue>,
    out: &mut Vec<Vec<String>>,
) {
    for (key, value) in map {
        let mut next = prefix.to_vec();
        next.push(key.clone());
        match value {
            JsonValue::Object(child) if !child.is_empty() => {
                collect_patch_paths(&next, child, out);
            }
            _ => out.push(next),
        }
    }
}

fn apply_patch_object(
    cursor: &mut TableCursor<'_>,
    prefix: &[String],
    map: &JsonMap<String, JsonValue>,
    schema: Option<&ConfigSchema>,
    changes: &mut Vec<ChangeRecord>,
) -> Result<()> {
    for (key, patch_val) in map {
        let mut path = prefix.to_vec();
        path.push(key.clone());
        let path_refs: Vec<&str> = path.iter().map(String::as_str).collect();
        let canonical = format_key_path(&path);

        let resolved_schema = if let Some(schema) = schema.filter(|s| s.strict) {
            let Some(resolved) = schema.lookup_path(&path_refs) else {
                bail!("unknown configuration field {canonical:?}");
            };
            ensure!(
                !resolved.read_only,
                "field {canonical:?} is read-only and cannot be modified"
            );
            Some(resolved)
        } else {
            None
        };

        let before = cursor.get_item(key);

        match patch_val {
            JsonValue::Null => {
                if let Some(prev) = before {
                    match cursor {
                        TableCursor::Standard(table) => {
                            table.remove(key);
                        }
                        TableCursor::Inline(inline) => {
                            inline.remove(key);
                        }
                    }
                    changes.push(ChangeRecord {
                        key: canonical,
                        op: ChangeOp::Unset,
                        before: Some(prev.json),
                        after: None,
                        redacted: false,
                    });
                }
            }
            JsonValue::Object(sub_map) => {
                if let Some(resolved) = &resolved_schema {
                    ensure!(
                        resolved.field_type == FieldType::Table,
                        "field {canonical:?} expects {}, not a table object",
                        resolved.field_type.display_name()
                    );
                }
                if before.is_none()
                    && !sub_map.is_empty()
                    && sub_map.values().all(JsonValue::is_null)
                {
                    continue;
                }
                let before_json = before.as_ref().map(|s| s.json.clone());
                match cursor {
                    TableCursor::Standard(table) => {
                        let needs_create = !matches!(
                            table.get(key),
                            Some(Item::Table(_)) | Some(Item::Value(Value::InlineTable(_)))
                        );
                        if needs_create {
                            let mut sub = Table::new();
                            if !sub_map.is_empty() && !has_direct_non_object_values(sub_map) {
                                sub.set_implicit(true);
                            }
                            table.insert(key, Item::Table(sub));
                        }
                        match table.get_mut(key).unwrap() {
                            Item::Table(sub) => {
                                let mut sub_cursor = TableCursor::Standard(sub);
                                apply_patch_object(&mut sub_cursor, &path, sub_map, schema, changes)?;
                                // Drop empty implicit/dotted wrappers if all nested patches were null deletions.
                                if !sub_map.is_empty()
                                    && sub.is_empty()
                                    && (sub.is_implicit() || sub.is_dotted())
                                {
                                    table.remove(key);
                                }
                            }
                            Item::Value(Value::InlineTable(sub)) => {
                                let mut sub_cursor = TableCursor::Inline(sub);
                                apply_patch_object(&mut sub_cursor, &path, sub_map, schema, changes)?;
                            }
                            _ => unreachable!(),
                        }
                    }
                    TableCursor::Inline(inline) => {
                        if !matches!(inline.get(key), Some(Value::InlineTable(_))) {
                            insert_inline_tidy(inline, key, Value::InlineTable(InlineTable::new()));
                        }
                        let Some(Value::InlineTable(sub)) = inline.get_mut(key) else {
                            unreachable!();
                        };
                        let mut sub_cursor = TableCursor::Inline(sub);
                        apply_patch_object(&mut sub_cursor, &path, sub_map, schema, changes)?;
                    }
                }
                if sub_map.is_empty() {
                    let after_json = cursor.get_item(key).map(|s| s.json);
                    if before_json != after_json {
                        changes.push(ChangeRecord {
                            key: canonical,
                            op: ChangeOp::Set,
                            before: before_json,
                            after: after_json,
                            redacted: false,
                        });
                    }
                }
            }
            other => {
                let bound = if let Some(resolved) = &resolved_schema {
                    bind_json_to_schema(&resolved.field_type, other.clone(), AssignOp::Set)
                        .with_context(|| format!("invalid patch value for {canonical:?}"))?
                } else {
                    bind_json_dynamic(before.as_ref().map(|s| &s.item), other.clone())
                        .with_context(|| format!("invalid patch value for {canonical:?}"))?
                };
                let before_json = before.as_ref().map(|s| s.json.clone());
                apply_bound_at_cursor(cursor, key, AssignOp::Set, bound, !prefix.is_empty())?;
                let after_json = cursor.get_item(key).map(|s| s.json);
                if before_json != after_json {
                    changes.push(ChangeRecord {
                        key: canonical,
                        op: ChangeOp::Set,
                        before: before_json,
                        after: after_json,
                        redacted: false,
                    });
                }
            }
        }
    }
    Ok(())
}

fn has_direct_non_object_values(map: &JsonMap<String, JsonValue>) -> bool {
    map.values()
        .any(|val| !matches!(val, JsonValue::Object(_) | JsonValue::Null))
}
