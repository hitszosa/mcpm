//! Lossless TOML CST navigation, `TableCursor` (`Standard` vs `Inline`), and `set` / `unset`
//! mutation primitives preserving comments, alignment, and hand-authored formatting.

// Imports

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value as JsonValue;
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value};

use super::{
    super::{
        config_doc::{ChangeOp, ChangeRecord, ValueType, ValueTypeHint},
        schema::ConfigSchema,
    },
    assign::{AssignOp, parse_assignment},
    bind::{BoundValue, bind_dynamic_value, bind_schema_value},
    path::{format_key_path, normalize_key_path},
    project::{
        inline_table_to_json, item_to_json, item_value_type, value_to_json, value_type_of_value,
    },
};

pub(super) enum TableCursor<'a> {
    Standard(&'a mut Table),
    Inline(&'a mut InlineTable),
}

impl TableCursor<'_> {
    pub(super) fn get_item(&self, key: &str) -> Option<ItemSnapshot> {
        match self {
            Self::Standard(table) => table
                .get(key)
                .filter(|i| !matches!(i, Item::None))
                .map(|item| ItemSnapshot {
                    item: item.clone(),
                    json: item_to_json(item),
                }),
            Self::Inline(inline) => inline.get(key).map(|val| ItemSnapshot {
                item: Item::Value(val.clone()),
                json: value_to_json(val),
            }),
        }
    }
}

pub(super) struct ItemSnapshot {
    pub(super) item: Item,
    pub(super) json: JsonValue,
}

/// Reads an owned `(ValueType, JsonValue)` snapshot at `segments`, supporting both standard
/// tables and inline tables seamlessly.
pub fn read_path_value(
    doc: &DocumentMut,
    segments: &[&str],
) -> Result<Option<(ValueType, JsonValue)>> {
    let Some((first, rest)) = segments.split_first() else {
        return Ok(None);
    };
    let Some(mut current) = doc.as_table().get(first) else {
        return Ok(None);
    };
    let mut traversed = vec![*first];
    for (idx, seg) in rest.iter().enumerate() {
        match current {
            Item::Table(table) => match table.get(seg) {
                Some(next) => {
                    current = next;
                    traversed.push(*seg);
                }
                None => return Ok(None),
            },
            Item::Value(Value::InlineTable(inline)) => {
                return read_inline_path(inline, &traversed, &rest[idx..]);
            }
            Item::ArrayOfTables(_) => {
                bail!(
                    "cannot traverse into array of tables at {:?}; query the whole array instead",
                    format_key_path(&traversed)
                );
            }
            Item::Value(other) => {
                bail!(
                    "cannot traverse into {} at {:?}; it is not a table",
                    value_type_of_value(other).as_str(),
                    format_key_path(&traversed)
                );
            }
            Item::None => return Ok(None),
        }
    }
    if matches!(current, Item::None) {
        return Ok(None);
    }
    Ok(Some((item_value_type(current), item_to_json(current))))
}

pub(super) fn apply_set(
    doc: &mut DocumentMut,
    expr: &str,
    hint: ValueTypeHint,
    schema: Option<&ConfigSchema>,
    changes: &mut Vec<ChangeRecord>,
) -> Result<()> {
    let assignment = parse_assignment(expr)?;
    let (segments, canonical) = normalize_key_path(assignment.key, schema)?;
    let seg_refs: Vec<&str> = segments.iter().map(String::as_str).collect();

    let resolved_schema = if let Some(schema) = schema.filter(|s| s.strict) {
        let Some(resolved) = schema.lookup_path(&seg_refs) else {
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

    // Inspect existing value (validates intermediate non-table conflicts before creating tables!).
    let existing_snapshot = inspect_existing_item(doc, &seg_refs)?;

    let bound = if let Some(resolved) = &resolved_schema {
        bind_schema_value(&resolved.field_type, assignment.raw_value, assignment.op, hint)
            .with_context(|| format!("invalid value for {canonical:?}"))?
    } else {
        bind_dynamic_value(
            existing_snapshot.as_ref().map(|s| &s.item),
            assignment.raw_value,
            assignment.op,
            hint,
        )
        .with_context(|| format!("invalid value for {canonical:?}"))?
    };

    // Idempotent `-=` on a missing key is a clean no-op without creating intermediate tables.
    if assignment.op == AssignOp::Remove && existing_snapshot.is_none() {
        return Ok(());
    }

    let before_json = existing_snapshot.as_ref().map(|s| s.json.clone());
    let (parent_segs, leaf) = segments.split_at(segments.len() - 1);
    let leaf = &leaf[0];

    let parent_refs: Vec<&str> = parent_segs.iter().map(String::as_str).collect();
    let mut cursor = navigate_or_create_parent(doc, &parent_refs)?;

    apply_bound_at_cursor(&mut cursor, leaf, assignment.op, bound, !parent_segs.is_empty())?;

    let after_json = read_path_value(doc, &seg_refs)?.map(|(_, json)| json);
    if before_json != after_json {
        changes.push(ChangeRecord {
            key: canonical,
            op: ChangeOp::Set,
            before: before_json,
            after: after_json,
            redacted: false,
        });
    }
    Ok(())
}

pub(super) fn apply_unset(
    doc: &mut DocumentMut,
    raw_key: &str,
    schema: Option<&ConfigSchema>,
    changes: &mut Vec<ChangeRecord>,
) -> Result<()> {
    let (segments, canonical) = normalize_key_path(raw_key, schema)?;
    let seg_refs: Vec<&str> = segments.iter().map(String::as_str).collect();

    if let Some(schema) = schema.filter(|s| s.strict) {
        let Some(resolved) = schema.lookup_path(&seg_refs) else {
            bail!("unknown configuration field {canonical:?}");
        };
        ensure!(
            !resolved.read_only,
            "field {canonical:?} is read-only and cannot be unset"
        );
    }

    // Validate intermediate path types (rejects e.g. `unset restart_on.delay`).
    let Some(existing) = inspect_existing_item(doc, &seg_refs)? else {
        return Ok(());
    };

    let removed = remove_at_path_table(doc.as_table_mut(), &seg_refs);
    if removed {
        changes.push(ChangeRecord {
            key: canonical,
            op: ChangeOp::Unset,
            before: Some(existing.json),
            after: None,
            redacted: false,
        });
    }
    Ok(())
}

pub(super) fn apply_bound_at_cursor(
    cursor: &mut TableCursor<'_>,
    leaf: &str,
    op: AssignOp,
    bound: BoundValue,
    is_non_root_parent: bool,
) -> Result<()> {
    match bound {
        BoundValue::Scalar(new_val) => {
            set_scalar_at_cursor(cursor, leaf, new_val, is_non_root_parent);
            Ok(())
        }
        BoundValue::Table(new_inline) => {
            set_table_at_cursor(cursor, leaf, new_inline);
            Ok(())
        }
        BoundValue::ArrayOfTables(tables) => {
            apply_array_of_tables_at_cursor(cursor, leaf, op, tables, is_non_root_parent)
        }
        BoundValue::ListElements(elements) => {
            apply_list_mutation_at_cursor(cursor, leaf, op, elements, is_non_root_parent)
        }
    }
}

/// Inserts a new key-value entry into an [`InlineTable`] while transferring any trailing
/// closing-brace whitespace from the previous last value so `{ b = 1 }` becomes
/// `{ b = 1, nested = { x = 2 } }` instead of `{ b = 1 , nested = { x = 2 } }`.
pub(super) fn insert_inline_tidy(inline: &mut InlineTable, key: &str, mut value: Value) {
    let transferred_suffix = inline.iter_mut().last().and_then(|(_, prev)| {
        let suffix = prev.decor().suffix()?.as_str()?;
        if !suffix.is_empty() && suffix.chars().all(|ch| ch == ' ' || ch == '\t') {
            let saved = suffix.to_owned();
            prev.decor_mut().set_suffix("");
            Some(saved)
        } else {
            None
        }
    });
    if let Some(suffix) = transferred_suffix {
        value.decor_mut().set_suffix(suffix);
    }
    inline.insert(key, value);
}

fn read_inline_path(
    inline: &InlineTable,
    prefix: &[&str],
    rest: &[&str],
) -> Result<Option<(ValueType, JsonValue)>> {
    let Some((head, tail)) = rest.split_first() else {
        return Ok(Some((ValueType::Table, inline_table_to_json(inline))));
    };
    let Some(mut current) = inline.get(head) else {
        return Ok(None);
    };
    let mut traversed: Vec<&str> = prefix.to_vec();
    traversed.push(*head);
    for seg in tail {
        match current {
            Value::InlineTable(sub) => match sub.get(seg) {
                Some(next) => {
                    current = next;
                    traversed.push(*seg);
                }
                None => return Ok(None),
            },
            other => {
                bail!(
                    "cannot traverse into {} at {:?}; it is not a table",
                    value_type_of_value(other).as_str(),
                    format_key_path(&traversed)
                );
            }
        }
    }
    Ok(Some((value_type_of_value(current), value_to_json(current))))
}

fn remove_at_path_table(table: &mut Table, segments: &[&str]) -> bool {
    let Some((head, tail)) = segments.split_first() else {
        return false;
    };
    if tail.is_empty() {
        return table.remove(head).is_some();
    }
    let removed = match table.get_mut(head) {
        Some(Item::Table(sub)) => remove_at_path_table(sub, tail),
        Some(Item::Value(Value::InlineTable(sub))) => remove_at_path_inline(sub, tail),
        _ => false,
    };
    if removed {
        // Clean up ONLY implicit or dotted empty wrapper tables; NEVER delete explicit [section] headers.
        let remove_wrapper = matches!(
            table.get(head),
            Some(Item::Table(sub)) if sub.is_empty() && (sub.is_implicit() || sub.is_dotted())
        );
        if remove_wrapper {
            table.remove(head);
        }
    }
    removed
}

fn remove_at_path_inline(inline: &mut InlineTable, segments: &[&str]) -> bool {
    let Some((head, tail)) = segments.split_first() else {
        return false;
    };
    if tail.is_empty() {
        return inline.remove(head).is_some();
    }
    match inline.get_mut(head) {
        Some(Value::InlineTable(sub)) => remove_at_path_inline(sub, tail),
        _ => false,
    }
}

fn inspect_existing_item(doc: &DocumentMut, segments: &[&str]) -> Result<Option<ItemSnapshot>> {
    let Some((first, rest)) = segments.split_first() else {
        return Ok(None);
    };
    let Some(mut current) = doc.as_table().get(first) else {
        return Ok(None);
    };
    let mut traversed = vec![*first];
    for (idx, seg) in rest.iter().enumerate() {
        match current {
            Item::Table(table) => match table.get(seg) {
                Some(next) => {
                    current = next;
                    traversed.push(*seg);
                }
                None => return Ok(None),
            },
            Item::Value(Value::InlineTable(inline)) => {
                return inspect_existing_inline(inline, &traversed, &rest[idx..]);
            }
            Item::ArrayOfTables(_) => {
                bail!(
                    "cannot traverse into array of tables at {:?}; replace or unset the whole array instead",
                    format_key_path(&traversed)
                );
            }
            Item::Value(other) => {
                bail!(
                    "cannot traverse into {} at {:?}; it is not a table",
                    value_type_of_value(other).as_str(),
                    format_key_path(&traversed)
                );
            }
            Item::None => return Ok(None),
        }
    }
    if matches!(current, Item::None) {
        return Ok(None);
    }
    Ok(Some(ItemSnapshot {
        item: current.clone(),
        json: item_to_json(current),
    }))
}

fn inspect_existing_inline(
    inline: &InlineTable,
    prefix: &[&str],
    rest: &[&str],
) -> Result<Option<ItemSnapshot>> {
    let Some((head, tail)) = rest.split_first() else {
        return Ok(Some(ItemSnapshot {
            item: Item::Value(Value::InlineTable(inline.clone())),
            json: inline_table_to_json(inline),
        }));
    };
    let Some(mut current) = inline.get(head) else {
        return Ok(None);
    };
    let mut traversed: Vec<&str> = prefix.to_vec();
    traversed.push(*head);
    for seg in tail {
        match current {
            Value::InlineTable(sub) => match sub.get(seg) {
                Some(next) => {
                    current = next;
                    traversed.push(*seg);
                }
                None => return Ok(None),
            },
            other => {
                bail!(
                    "cannot traverse into {} at {:?}; it is not a table",
                    value_type_of_value(other).as_str(),
                    format_key_path(&traversed)
                );
            }
        }
    }
    Ok(Some(ItemSnapshot {
        item: Item::Value(current.clone()),
        json: value_to_json(current),
    }))
}

fn navigate_or_create_parent<'a>(
    doc: &'a mut DocumentMut,
    parent_segments: &[&str],
) -> Result<TableCursor<'a>> {
    let mut cursor = TableCursor::Standard(doc.as_table_mut());
    let mut traversed = Vec::new();
    for seg in parent_segments {
        traversed.push(*seg);
        cursor = match cursor {
            TableCursor::Standard(table) => {
                if !table.contains_key(seg) || matches!(table.get(seg), Some(Item::None)) {
                    let mut sub = Table::new();
                    sub.set_implicit(true);
                    table.insert(seg, Item::Table(sub));
                }
                match table.get_mut(seg).unwrap() {
                    Item::Table(sub) => TableCursor::Standard(sub),
                    Item::Value(Value::InlineTable(sub)) => TableCursor::Inline(sub),
                    Item::ArrayOfTables(_) => {
                        bail!(
                            "cannot traverse into array of tables at {:?}; replace or unset the whole array instead",
                            format_key_path(&traversed)
                        );
                    }
                    Item::Value(other) => {
                        bail!(
                            "cannot traverse into {} at {:?}; it is not a table",
                            value_type_of_value(other).as_str(),
                            format_key_path(&traversed)
                        );
                    }
                    Item::None => unreachable!(),
                }
            }
            TableCursor::Inline(inline) => {
                if !inline.contains_key(seg) {
                    insert_inline_tidy(inline, seg, Value::InlineTable(InlineTable::new()));
                }
                match inline.get_mut(seg).unwrap() {
                    Value::InlineTable(sub) => TableCursor::Inline(sub),
                    other => {
                        bail!(
                            "cannot traverse into {} at {:?}; it is not a table",
                            value_type_of_value(other).as_str(),
                            format_key_path(&traversed)
                        );
                    }
                }
            }
        };
    }
    Ok(cursor)
}

fn set_scalar_at_cursor(
    cursor: &mut TableCursor<'_>,
    leaf: &str,
    mut new_val: Value,
    is_non_root_parent: bool,
) {
    match cursor {
        TableCursor::Standard(table) => {
            if is_non_root_parent && table.is_implicit() && !table.is_dotted() {
                table.set_implicit(false);
            }
            if let Some((_, item)) = table.get_key_value_mut(leaf) {
                if let Some(existing) = item.as_value() {
                    *new_val.decor_mut() = existing.decor().clone();
                }
                *item = Item::Value(new_val);
            } else {
                table.insert(leaf, Item::Value(new_val));
            }
        }
        TableCursor::Inline(inline) => {
            if let Some((_, existing)) = inline.get_key_value_mut(leaf) {
                if let Some(existing_val) = existing.as_value() {
                    *new_val.decor_mut() = existing_val.decor().clone();
                }
                *existing = Item::Value(new_val);
            } else {
                insert_inline_tidy(inline, leaf, new_val);
            }
        }
    }
}

fn set_table_at_cursor(cursor: &mut TableCursor<'_>, leaf: &str, new_inline: InlineTable) {
    match cursor {
        TableCursor::Standard(table) => {
            if let Some((_, item)) = table.get_key_value_mut(leaf) {
                match item {
                    Item::Table(existing_table) => {
                        // Preserve section header decor & file position; replace only child entries.
                        existing_table.clear();
                        if existing_table.is_implicit() && !existing_table.is_dotted() {
                            existing_table.set_implicit(false);
                        }
                        populate_table_from_inline(existing_table, new_inline);
                        return;
                    }
                    Item::Value(Value::InlineTable(existing_inline)) => {
                        let mut replacement = Value::InlineTable(new_inline);
                        *replacement.decor_mut() = existing_inline.decor().clone();
                        *item = Item::Value(replacement);
                        return;
                    }
                    _ => {}
                }
            }
            let mut new_table = Table::new();
            populate_table_from_inline(&mut new_table, new_inline);
            table.insert(leaf, Item::Table(new_table));
        }
        TableCursor::Inline(inline) => {
            let mut replacement = Value::InlineTable(new_inline);
            if let Some((_, existing)) = inline.get_key_value_mut(leaf) {
                if let Some(existing_val) = existing.as_value() {
                    *replacement.decor_mut() = existing_val.decor().clone();
                }
                *existing = Item::Value(replacement);
            } else {
                insert_inline_tidy(inline, leaf, replacement);
            }
        }
    }
}

fn populate_table_from_inline(target: &mut Table, source: InlineTable) {
    for (key, mut value) in source.into_iter() {
        value.decor_mut().clear();
        target.insert(&key, Item::Value(value));
    }
}

fn apply_array_of_tables_at_cursor(
    cursor: &mut TableCursor<'_>,
    leaf: &str,
    op: AssignOp,
    tables: Vec<InlineTable>,
    is_non_root_parent: bool,
) -> Result<()> {
    match cursor {
        TableCursor::Standard(table) => match op {
            AssignOp::Set => {
                if tables.is_empty() {
                    set_scalar_at_cursor(
                        &mut TableCursor::Standard(table),
                        leaf,
                        Value::Array(Array::new()),
                        is_non_root_parent,
                    );
                } else {
                    let mut aot = ArrayOfTables::new();
                    for inline in tables {
                        let mut entry = Table::new();
                        populate_table_from_inline(&mut entry, inline);
                        aot.push(entry);
                    }
                    table.insert(leaf, Item::ArrayOfTables(aot));
                }
                Ok(())
            }
            AssignOp::Append => {
                if let Some(existing) = table.get_mut(leaf) {
                    match existing {
                        Item::ArrayOfTables(aot) => {
                            for inline in tables {
                                let mut entry = Table::new();
                                populate_table_from_inline(&mut entry, inline);
                                aot.push(entry);
                            }
                            return Ok(());
                        }
                        Item::Value(Value::Array(arr)) => {
                            let values = tables.into_iter().map(Value::InlineTable).collect();
                            append_array_preserving_format(arr, values);
                            return Ok(());
                        }
                        _ => bail!("existing value at {leaf:?} is not an array of tables"),
                    }
                }
                if !tables.is_empty() {
                    let mut aot = ArrayOfTables::new();
                    for inline in tables {
                        let mut entry = Table::new();
                        populate_table_from_inline(&mut entry, inline);
                        aot.push(entry);
                    }
                    table.insert(leaf, Item::ArrayOfTables(aot));
                }
                Ok(())
            }
            AssignOp::Remove => {
                bail!("operator '-=' is not supported for array-of-tables fields")
            }
        },
        TableCursor::Inline(inline) => {
            let values: Vec<Value> = tables.into_iter().map(Value::InlineTable).collect();
            match op {
                AssignOp::Set => {
                    let mut arr = Array::new();
                    for val in values {
                        arr.push(val);
                    }
                    set_scalar_at_cursor(
                        &mut TableCursor::Inline(inline),
                        leaf,
                        Value::Array(arr),
                        is_non_root_parent,
                    );
                    Ok(())
                }
                AssignOp::Append => {
                    if let Some(Value::Array(arr)) = inline.get_mut(leaf) {
                        append_array_preserving_format(arr, values);
                    } else if !inline.contains_key(leaf) {
                        let mut arr = Array::new();
                        for val in values {
                            arr.push(val);
                        }
                        insert_inline_tidy(inline, leaf, Value::Array(arr));
                    } else {
                        bail!("existing value at {leaf:?} is not an array");
                    }
                    Ok(())
                }
                AssignOp::Remove => {
                    bail!("operator '-=' is not supported for array-of-tables fields")
                }
            }
        }
    }
}

fn apply_list_mutation_at_cursor(
    cursor: &mut TableCursor<'_>,
    leaf: &str,
    op: AssignOp,
    elements: Vec<Value>,
    is_non_root_parent: bool,
) -> Result<()> {
    match cursor {
        TableCursor::Standard(table) => {
            if is_non_root_parent && table.is_implicit() && !table.is_dotted() {
                table.set_implicit(false);
            }
            match table.get_mut(leaf) {
                Some(Item::Value(Value::Array(arr))) => {
                    match op {
                        AssignOp::Append => append_array_preserving_format(arr, elements),
                        AssignOp::Remove => remove_array_preserving_format(arr, &elements),
                        AssignOp::Set => unreachable!(),
                    }
                    Ok(())
                }
                Some(Item::None) | None => {
                    if op == AssignOp::Append {
                        let mut arr = Array::new();
                        append_array_preserving_format(&mut arr, elements);
                        table.insert(leaf, Item::Value(Value::Array(arr)));
                    }
                    Ok(())
                }
                Some(other) => bail!(
                    "cannot apply list operator to existing {} at {leaf:?}",
                    item_value_type(other).as_str()
                ),
            }
        }
        TableCursor::Inline(inline) => match inline.get_mut(leaf) {
            Some(Value::Array(arr)) => {
                match op {
                    AssignOp::Append => append_array_preserving_format(arr, elements),
                    AssignOp::Remove => remove_array_preserving_format(arr, &elements),
                    AssignOp::Set => unreachable!(),
                }
                Ok(())
            }
            None => {
                if op == AssignOp::Append {
                    let mut arr = Array::new();
                    append_array_preserving_format(&mut arr, elements);
                    insert_inline_tidy(inline, leaf, Value::Array(arr));
                }
                Ok(())
            }
            Some(other) => bail!(
                "cannot apply list operator to existing {} at {leaf:?}",
                value_type_of_value(other).as_str()
            ),
        },
    }
}

/// Appends elements to `arr` WITHOUT calling `Array::fmt()`, preserving multiline indentation and
/// all in-array `#` comments.
fn append_array_preserving_format(arr: &mut Array, elements: Vec<Value>) {
    if elements.is_empty() {
        return;
    }
    let multiline = arr
        .trailing()
        .as_str()
        .is_some_and(|s| s.contains('\n'))
        || arr.iter().any(|elem| {
            elem.decor()
                .prefix()
                .and_then(|raw| raw.as_str())
                .is_some_and(|s| s.contains('\n'))
        });
    let indent = if multiline {
        arr.iter()
            .filter_map(|elem| {
                let prefix = elem.decor().prefix()?.as_str()?;
                let after_nl = prefix.rsplit('\n').next()?;
                if after_nl.chars().all(|ch| ch == ' ' || ch == '\t') {
                    Some(after_nl.to_owned())
                } else {
                    None
                }
            })
            .last()
            .unwrap_or_else(|| "  ".to_owned())
    } else {
        String::new()
    };

    for mut value in elements {
        if multiline {
            value.decor_mut().set_prefix(format!("\n{indent}"));
            value.decor_mut().set_suffix("");
        } else if arr.is_empty() {
            value.decor_mut().set_prefix("");
            value.decor_mut().set_suffix("");
        } else {
            value.decor_mut().set_prefix(" ");
            value.decor_mut().set_suffix("");
        }
        arr.push_formatted(value);
    }
}

/// Removes matching elements from `arr` WITHOUT calling `Array::fmt()`, preserving multiline
/// formatting and in-array comments on surviving elements (including inline comments attached to
/// the preceding element's comma that `toml_edit` stores in the next element's prefix).
fn remove_array_preserving_format(arr: &mut Array, targets: &[Value]) {
    if targets.is_empty() || arr.is_empty() {
        return;
    }
    let target_json: Vec<JsonValue> = targets.iter().map(value_to_json).collect();
    for index in (0..arr.len()).rev() {
        let Some(elem) = arr.get(index) else {
            continue;
        };
        let elem_json = value_to_json(elem);
        if target_json.iter().any(|target| *target == elem_json) {
            let removed = arr.remove(index);
            if index > 0
                && let Some(prefix) = removed.decor().prefix().and_then(|raw| raw.as_str())
                && let Some(nl_pos) = prefix.find('\n')
            {
                let prev_inline_comment = &prefix[..nl_pos];
                if prev_inline_comment.contains('#') {
                    if let Some(next_elem) = arr.get_mut(index) {
                        let next_prefix = next_elem
                            .decor()
                            .prefix()
                            .and_then(|raw| raw.as_str())
                            .unwrap_or("")
                            .to_owned();
                        next_elem
                            .decor_mut()
                            .set_prefix(format!("{prev_inline_comment}{next_prefix}"));
                    } else {
                        let trailing = arr.trailing().as_str().unwrap_or("").to_owned();
                        arr.set_trailing(format!("{prev_inline_comment}{trailing}"));
                    }
                }
            }
        }
    }
    if let Some(first) = arr.get_mut(0)
        && let Some(prefix) = first.decor().prefix().and_then(|raw| raw.as_str())
        && !prefix.contains('\n')
        && !prefix.contains('#')
        && !prefix.is_empty()
    {
        let trimmed = prefix.trim_start_matches([' ', '\t']).to_owned();
        first.decor_mut().set_prefix(trimmed);
    }
}
