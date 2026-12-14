//! Read-only JSON, ordered section (`show --console`), and flat leaf (`show --tsv`) projections
//! over a `toml_edit` CST.

// Imports

use serde_json::{Map as JsonMap, Number as JsonNumber, Value as JsonValue};
use toml_edit::{DocumentMut, InlineTable, Item, Table, Value};

use super::{
    super::config_doc::{
        FlatEntry, ShowDocument, ShowSection, ShowSectionEntry, ShowSectionKind, ValueType,
    },
    path::{format_key_path, format_key_segment},
};

/// Extracts ordered sections, flat leaf entries, and the JSON object tree from a TOML CST.
pub fn extract_show_document(doc: &DocumentMut, raw: Option<String>) -> ShowDocument {
    let data = table_to_json(doc.as_table());
    let mut sections = Vec::new();
    collect_table_sections(&[], doc.as_table(), true, &mut sections);
    let mut entries = Vec::new();
    collect_table_flat_entries(&[], doc.as_table(), &mut entries);
    ShowDocument {
        data,
        sections,
        entries,
        raw,
        secrets_redacted: Vec::new(),
    }
}

pub fn item_value_type(item: &Item) -> ValueType {
    match item {
        Item::Value(val) => value_type_of_value(val),
        Item::Table(_) => ValueType::Table,
        Item::ArrayOfTables(_) => ValueType::ArrayOfTables,
        Item::None => ValueType::Table,
    }
}

pub fn value_type_of_value(value: &Value) -> ValueType {
    match value {
        Value::String(_) => ValueType::String,
        Value::Integer(_) => ValueType::Integer,
        Value::Float(_) => ValueType::Float,
        Value::Boolean(_) => ValueType::Boolean,
        Value::Datetime(_) => ValueType::Datetime,
        Value::Array(_) => ValueType::Array,
        Value::InlineTable(_) => ValueType::Table,
    }
}

pub fn item_to_json(item: &Item) -> JsonValue {
    match item {
        Item::Value(val) => value_to_json(val),
        Item::Table(table) => table_to_json(table),
        Item::ArrayOfTables(aot) => JsonValue::Array(aot.iter().map(table_to_json).collect()),
        Item::None => JsonValue::Null,
    }
}

pub(super) fn inline_table_to_json(inline: &InlineTable) -> JsonValue {
    let mut map = JsonMap::new();
    for (key, val) in inline.iter() {
        map.insert(key.to_owned(), value_to_json(val));
    }
    JsonValue::Object(map)
}

pub(super) fn value_to_json(value: &Value) -> JsonValue {
    match value {
        Value::String(s) => JsonValue::String(s.value().clone()),
        Value::Integer(i) => JsonValue::Number(JsonNumber::from(*i.value())),
        Value::Float(f) => JsonNumber::from_f64(*f.value())
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
        Value::Boolean(b) => JsonValue::Bool(*b.value()),
        Value::Datetime(dt) => JsonValue::String(dt.value().to_string()),
        Value::Array(arr) => JsonValue::Array(arr.iter().map(value_to_json).collect()),
        Value::InlineTable(inline) => inline_table_to_json(inline),
    }
}

fn table_to_json(table: &Table) -> JsonValue {
    let mut map = JsonMap::new();
    for (key, item) in table.iter() {
        if matches!(item, Item::None) {
            continue;
        }
        map.insert(key.to_owned(), item_to_json(item));
    }
    JsonValue::Object(map)
}

fn clean_toml_literal(value: &Value) -> String {
    let mut cloned = value.clone();
    cloned.decor_mut().clear();
    if let Value::Array(arr) = &mut cloned {
        arr.fmt();
    }
    cloned.to_string()
}

fn scalar_tsv_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.value().clone(),
        Value::Integer(i) => i.value().to_string(),
        Value::Float(f) => f.value().to_string(),
        Value::Boolean(b) => b.value().to_string(),
        Value::Datetime(dt) => dt.value().to_string(),
        Value::Array(_) | Value::InlineTable(_) => {
            serde_json::to_string(&value_to_json(value)).unwrap_or_default()
        }
    }
}

fn collect_table_sections(
    prefix: &[String],
    table: &Table,
    is_root: bool,
    out: &mut Vec<ShowSection>,
) {
    let mut direct_entries = Vec::new();
    for (key, item) in table.iter() {
        if let Item::Value(val) = item
            && !val.is_inline_table()
        {
            direct_entries.push(ShowSectionEntry {
                key: key.to_owned(),
                display_key: format_key_segment(key),
                value_type: value_type_of_value(val),
                value: value_to_json(val),
                formatted_value: clean_toml_literal(val),
                redacted: false,
            });
        }
    }

    if is_root {
        if !direct_entries.is_empty() {
            out.push(ShowSection {
                kind: ShowSectionKind::Root,
                header: None,
                entries: direct_entries,
            });
        }
    } else {
        let explicit_empty = table.is_empty() && !table.is_implicit() && !table.is_dotted();
        if !direct_entries.is_empty() || explicit_empty {
            out.push(ShowSection {
                kind: ShowSectionKind::Table,
                header: Some(format_key_path(prefix)),
                entries: direct_entries,
            });
        }
    }

    for (key, item) in table.iter() {
        let mut child_path = prefix.to_vec();
        child_path.push(key.to_owned());
        match item {
            Item::Table(sub) => collect_table_sections(&child_path, sub, false, out),
            Item::Value(Value::InlineTable(inline)) => {
                collect_inline_sections(&child_path, inline, out);
            }
            Item::ArrayOfTables(aot) => {
                let header = format_key_path(&child_path);
                for entry_table in aot.iter() {
                    let mut entries = Vec::new();
                    for (entry_key, entry_item) in entry_table.iter() {
                        if let Item::Value(val) = entry_item {
                            entries.push(ShowSectionEntry {
                                key: entry_key.to_owned(),
                                display_key: format_key_segment(entry_key),
                                value_type: value_type_of_value(val),
                                value: value_to_json(val),
                                formatted_value: clean_toml_literal(val),
                                redacted: false,
                            });
                        }
                    }
                    out.push(ShowSection {
                        kind: ShowSectionKind::ArrayOfTables,
                        header: Some(header.clone()),
                        entries,
                    });
                }
            }
            Item::Value(_) | Item::None => {}
        }
    }
}

fn collect_inline_sections(prefix: &[String], inline: &InlineTable, out: &mut Vec<ShowSection>) {
    let mut direct_entries = Vec::new();
    for (key, val) in inline.iter() {
        if !val.is_inline_table() {
            direct_entries.push(ShowSectionEntry {
                key: key.to_owned(),
                display_key: format_key_segment(key),
                value_type: value_type_of_value(val),
                value: value_to_json(val),
                formatted_value: clean_toml_literal(val),
                redacted: false,
            });
        }
    }
    if !direct_entries.is_empty() || inline.is_empty() {
        out.push(ShowSection {
            kind: ShowSectionKind::Table,
            header: Some(format_key_path(prefix)),
            entries: direct_entries,
        });
    }
    for (key, val) in inline.iter() {
        if let Value::InlineTable(sub) = val {
            let mut child_path = prefix.to_vec();
            child_path.push(key.to_owned());
            collect_inline_sections(&child_path, sub, out);
        }
    }
}

fn collect_table_flat_entries(prefix: &[String], table: &Table, out: &mut Vec<FlatEntry>) {
    for (key, item) in table.iter() {
        let mut child_path = prefix.to_vec();
        child_path.push(key.to_owned());
        match item {
            Item::Table(sub) => collect_table_flat_entries(&child_path, sub, out),
            Item::Value(Value::InlineTable(inline)) => {
                collect_inline_flat_entries(&child_path, inline, out);
            }
            Item::ArrayOfTables(aot) => {
                let json = JsonValue::Array(aot.iter().map(table_to_json).collect());
                let tsv_value = serde_json::to_string(&json).unwrap_or_default();
                out.push(FlatEntry {
                    key: format_key_path(&child_path),
                    value_type: ValueType::ArrayOfTables,
                    value: json,
                    tsv_value,
                    redacted: false,
                });
            }
            Item::Value(val) => {
                let value_type = value_type_of_value(val);
                let json = value_to_json(val);
                let tsv_value = scalar_tsv_string(val);
                out.push(FlatEntry {
                    key: format_key_path(&child_path),
                    value_type,
                    value: json,
                    tsv_value,
                    redacted: false,
                });
            }
            Item::None => {}
        }
    }
}

fn collect_inline_flat_entries(prefix: &[String], inline: &InlineTable, out: &mut Vec<FlatEntry>) {
    for (key, val) in inline.iter() {
        let mut child_path = prefix.to_vec();
        child_path.push(key.to_owned());
        match val {
            Value::InlineTable(sub) => collect_inline_flat_entries(&child_path, sub, out),
            other => {
                let value_type = value_type_of_value(other);
                let json = value_to_json(other);
                let tsv_value = scalar_tsv_string(other);
                out.push(FlatEntry {
                    key: format_key_path(&child_path),
                    value_type,
                    value: json,
                    tsv_value,
                    redacted: false,
                });
            }
        }
    }
}
