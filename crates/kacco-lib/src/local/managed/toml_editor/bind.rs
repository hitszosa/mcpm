//! Schema-driven and 3-layer dynamic TOML value binding and validation.

// Imports

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Map as JsonMap, Value as JsonValue};
use toml_edit::{Array, InlineTable, Item, Value};

use super::{
    super::{
        config_doc::{ValueType, ValueTypeHint},
        schema::{FieldType, unquote_cli_string},
    },
    assign::AssignOp,
    project::value_type_of_value,
};

/// Typed TOML value ready for CST insertion.
#[derive(Debug, Clone)]
pub enum BoundValue {
    Scalar(Value),
    ListElements(Vec<Value>),
    Table(InlineTable),
    ArrayOfTables(Vec<InlineTable>),
}

/// Binds a raw CLI value string against a strict schema [`FieldType`].
pub fn bind_schema_value(
    field_type: &FieldType,
    raw: &str,
    op: AssignOp,
    hint: ValueTypeHint,
) -> Result<BoundValue> {
    if hint == ValueTypeHint::Json {
        let json = parse_strict_json_non_null(raw)?;
        return bind_json_to_schema(field_type, json, op);
    }

    if hint == ValueTypeHint::Toml {
        let parsed = parse_toml_literal(raw)?;
        return bind_toml_to_schema(field_type, parsed, op);
    }

    if hint != ValueTypeHint::Auto {
        let parsed = parse_explicit_primitive(raw, hint)?;
        return bind_toml_to_schema(field_type, parsed, op);
    }

    // Schema-driven zero-guess auto binding.
    match (field_type, op) {
        (FieldType::String, AssignOp::Set) => {
            Ok(BoundValue::Scalar(Value::from(unquote_cli_string(raw))))
        }
        (FieldType::Enum(variants), AssignOp::Set) => {
            let text = unquote_cli_string(raw);
            ensure!(
                variants.contains(&text.as_str()),
                "invalid value {text:?}; expected one of: {}",
                variants.join(", ")
            );
            Ok(BoundValue::Scalar(Value::from(text)))
        }
        (FieldType::Bool, AssignOp::Set) => {
            Ok(BoundValue::Scalar(Value::from(parse_strict_bool(raw)?)))
        }
        (FieldType::U16, AssignOp::Set) => {
            let n = parse_strict_u16(raw)?;
            Ok(BoundValue::Scalar(Value::from(i64::from(n))))
        }
        (FieldType::U32, AssignOp::Set) => {
            let n = parse_strict_u32(raw)?;
            Ok(BoundValue::Scalar(Value::from(i64::from(n))))
        }
        (FieldType::F64, AssignOp::Set) => {
            let n = parse_strict_f64(raw)?;
            Ok(BoundValue::Scalar(Value::from(n)))
        }
        (FieldType::Custom(spec), AssignOp::Set) => {
            let toml_val = (spec.bind_auto)(raw)?;
            (spec.validate_value)(&toml_val)?;
            Ok(BoundValue::Scalar(toml_to_edit_value(toml_val)?))
        }
        (FieldType::List(elem_ty), AssignOp::Set) => {
            ensure!(
                raw.trim_start().starts_with('['),
                "replacing a list field with '=' requires a TOML array literal '[...]'"
            );
            let value = parse_toml_literal(raw)?;
            let Value::Array(arr) = value else {
                bail!("expected a TOML array literal '[...]'");
            };
            validate_array_elements(&arr, elem_ty)?;
            Ok(BoundValue::Scalar(Value::Array(arr)))
        }
        (FieldType::List(elem_ty), AssignOp::Append | AssignOp::Remove) => {
            if raw.trim_start().starts_with('[') {
                let value = parse_toml_literal(raw)?;
                let Value::Array(arr) = value else {
                    bail!("expected a TOML array literal '[...]'");
                };
                validate_array_elements(&arr, elem_ty)?;
                Ok(BoundValue::ListElements(arr.iter().cloned().collect()))
            } else {
                let single = bind_schema_value(elem_ty, raw, AssignOp::Set, ValueTypeHint::Auto)?;
                match single {
                    BoundValue::Scalar(val) => Ok(BoundValue::ListElements(vec![val])),
                    _ => bail!("expected a scalar list element"),
                }
            }
        }
        (FieldType::Table, AssignOp::Set) => {
            ensure!(
                raw.trim_start().starts_with('{'),
                "replacing a table with '=' requires a TOML inline table literal '{{ ... }}'"
            );
            let value = parse_toml_literal(raw)?;
            let Value::InlineTable(inline) = value else {
                bail!("expected a TOML inline table literal '{{ ... }}'");
            };
            Ok(BoundValue::Table(inline))
        }
        (FieldType::ArrayOfTables, AssignOp::Set) => {
            ensure!(
                raw.trim_start().starts_with('['),
                "replacing an array of tables with '=' requires a TOML array of inline tables '[{{ ... }}]' or '[]'"
            );
            let value = parse_toml_literal(raw)?;
            let Value::Array(arr) = value else {
                bail!("expected a TOML array of inline tables '[{{ ... }}]'");
            };
            let tables = extract_inline_tables(arr)?;
            Ok(BoundValue::ArrayOfTables(tables))
        }
        (FieldType::ArrayOfTables, AssignOp::Append) => {
            let trimmed = raw.trim_start();
            if trimmed.starts_with('[') {
                let value = parse_toml_literal(raw)?;
                let Value::Array(arr) = value else {
                    bail!("expected a TOML inline table '{{ ... }}' or array '[{{ ... }}]'");
                };
                Ok(BoundValue::ArrayOfTables(extract_inline_tables(arr)?))
            } else if trimmed.starts_with('{') {
                let value = parse_toml_literal(raw)?;
                let Value::InlineTable(inline) = value else {
                    bail!("expected a TOML inline table '{{ ... }}'");
                };
                Ok(BoundValue::ArrayOfTables(vec![inline]))
            } else {
                bail!(
                    "appending to an array of tables requires a TOML inline table '{{ ... }}' or '[{{ ... }}]'"
                );
            }
        }
        (FieldType::ArrayOfTables, AssignOp::Remove) => {
            bail!(
                "operator '-=' is not supported for array-of-tables fields; use 'unset' or '=' replacement instead"
            );
        }
        (_, AssignOp::Append | AssignOp::Remove) => {
            bail!("list operators ('+=' / '-=') require a list field");
        }
    }
}

/// Binds a raw CLI value string for schema-less TOML files (`velocity.toml`) using the 3-layer
/// type resolution strategy:
/// 1. Explicit `--type` override (`hint != Auto`)
/// 2. Existing-key type anchoring (`existing = Some(...)`)
/// 3. Conservative `auto` inference for new keys (no underscore ints, no implicit datetime)
pub fn bind_dynamic_value(
    existing: Option<&Item>,
    raw: &str,
    op: AssignOp,
    hint: ValueTypeHint,
) -> Result<BoundValue> {
    if hint != ValueTypeHint::Auto {
        return bind_dynamic_explicit(existing, raw, op, hint);
    }

    if let Some(item) = existing {
        match item {
            Item::Value(Value::String(_)) => {
                ensure!(
                    op == AssignOp::Set,
                    "list operators ('+=' / '-=') require an array key"
                );
                return Ok(BoundValue::Scalar(Value::from(unquote_cli_string(raw))));
            }
            Item::Value(Value::Boolean(_)) => {
                ensure!(
                    op == AssignOp::Set,
                    "list operators ('+=' / '-=') require an array key"
                );
                return Ok(BoundValue::Scalar(Value::from(parse_strict_bool(raw)?)));
            }
            Item::Value(Value::Integer(_)) => {
                ensure!(
                    op == AssignOp::Set,
                    "list operators ('+=' / '-=') require an array key"
                );
                return Ok(BoundValue::Scalar(Value::from(parse_strict_i64(raw)?)));
            }
            Item::Value(Value::Float(_)) => {
                ensure!(
                    op == AssignOp::Set,
                    "list operators ('+=' / '-=') require an array key"
                );
                return Ok(BoundValue::Scalar(Value::from(parse_strict_f64(raw)?)));
            }
            Item::Value(Value::Datetime(_)) => {
                ensure!(
                    op == AssignOp::Set,
                    "list operators ('+=' / '-=') require an array key"
                );
                let parsed = parse_toml_literal(raw)?;
                ensure!(
                    parsed.is_datetime(),
                    "expected a TOML datetime literal matching existing key type"
                );
                return Ok(BoundValue::Scalar(parsed));
            }
            Item::Value(Value::Array(existing_arr)) => {
                return bind_dynamic_array(existing_arr, raw, op);
            }
            Item::Table(_) | Item::Value(Value::InlineTable(_)) => {
                ensure!(
                    op == AssignOp::Set,
                    "list operators ('+=' / '-=') are not supported for tables"
                );
                ensure!(
                    raw.trim_start().starts_with('{'),
                    "replacing an existing table with '=' requires a TOML inline table '{{ ... }}'"
                );
                let Value::InlineTable(inline) = parse_toml_literal(raw)? else {
                    bail!("expected a TOML inline table '{{ ... }}'");
                };
                return Ok(BoundValue::Table(inline));
            }
            Item::ArrayOfTables(_) => {
                return bind_schema_value(&FieldType::ArrayOfTables, raw, op, ValueTypeHint::Auto);
            }
            Item::None => {}
        }
    }

    match op {
        AssignOp::Set => parse_conservative_auto(raw),
        AssignOp::Append | AssignOp::Remove => {
            if raw.trim_start().starts_with('[') {
                let Value::Array(arr) = parse_toml_literal(raw)? else {
                    bail!("expected a TOML array literal '[...]'");
                };
                Ok(BoundValue::ListElements(arr.iter().cloned().collect()))
            } else {
                match parse_conservative_auto(raw)? {
                    BoundValue::Scalar(val) => Ok(BoundValue::ListElements(vec![val])),
                    BoundValue::Table(inline) => {
                        Ok(BoundValue::ListElements(vec![Value::InlineTable(inline)]))
                    }
                    BoundValue::ArrayOfTables(tables) => Ok(BoundValue::ArrayOfTables(tables)),
                    BoundValue::ListElements(vals) => Ok(BoundValue::ListElements(vals)),
                }
            }
        }
    }
}

pub(super) fn bind_json_to_schema(
    field_type: &FieldType,
    json: JsonValue,
    op: AssignOp,
) -> Result<BoundValue> {
    match (field_type, op) {
        (FieldType::ArrayOfTables, AssignOp::Set) => {
            let JsonValue::Array(items) = json else {
                bail!("expected a JSON array of objects for array_of_tables field");
            };
            let mut tables = Vec::with_capacity(items.len());
            for item in items {
                let JsonValue::Object(obj) = item else {
                    bail!("array_of_tables elements must be JSON objects");
                };
                tables.push(json_object_to_inline_table(obj)?);
            }
            Ok(BoundValue::ArrayOfTables(tables))
        }
        (FieldType::ArrayOfTables, AssignOp::Append) => match json {
            JsonValue::Object(obj) => Ok(BoundValue::ArrayOfTables(vec![
                json_object_to_inline_table(obj)?,
            ])),
            JsonValue::Array(items) => {
                let mut tables = Vec::with_capacity(items.len());
                for item in items {
                    let JsonValue::Object(obj) = item else {
                        bail!("array_of_tables elements must be JSON objects");
                    };
                    tables.push(json_object_to_inline_table(obj)?);
                }
                Ok(BoundValue::ArrayOfTables(tables))
            }
            _ => bail!("expected a JSON object or array of objects for array_of_tables"),
        },
        (FieldType::Table, AssignOp::Set) => {
            let JsonValue::Object(obj) = json else {
                bail!("expected a JSON object for table field");
            };
            Ok(BoundValue::Table(json_object_to_inline_table(obj)?))
        }
        _ => {
            let toml_val = json_to_toml_value(json)?;
            bind_toml_to_schema(field_type, toml_val, op)
        }
    }
}

pub(super) fn bind_json_dynamic(existing: Option<&Item>, json: JsonValue) -> Result<BoundValue> {
    match json {
        JsonValue::Null => bail!("JSON null cannot be converted to a TOML value"),
        JsonValue::Object(obj) => Ok(BoundValue::Table(json_object_to_inline_table(obj)?)),
        JsonValue::Array(items)
            if matches!(existing, Some(Item::ArrayOfTables(_)))
                && items.iter().all(JsonValue::is_object) =>
        {
            let mut tables = Vec::with_capacity(items.len());
            for item in items {
                let JsonValue::Object(obj) = item else {
                    unreachable!();
                };
                tables.push(json_object_to_inline_table(obj)?);
            }
            Ok(BoundValue::ArrayOfTables(tables))
        }
        other => Ok(BoundValue::Scalar(json_to_toml_value(other)?)),
    }
}

fn parse_toml_literal(raw: &str) -> Result<Value> {
    raw.trim()
        .parse::<Value>()
        .with_context(|| format!("invalid TOML literal {raw:?}"))
}

fn parse_strict_bool(raw: &str) -> Result<bool> {
    match raw.trim() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => bail!("invalid boolean {raw:?}; expected \"true\" or \"false\""),
    }
}

fn parse_strict_i64(raw: &str) -> Result<i64> {
    let trimmed = raw.trim();
    ensure!(
        is_pure_decimal_int(trimmed),
        "invalid integer {raw:?}; expected a decimal integer without underscores"
    );
    trimmed
        .parse::<i64>()
        .with_context(|| format!("integer {raw:?} is out of range for i64"))
}

fn parse_strict_u16(raw: &str) -> Result<u16> {
    let trimmed = raw.trim();
    ensure!(
        !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit()),
        "invalid u16 integer {raw:?}; expected an unsigned decimal integer (0..=65535)"
    );
    trimmed
        .parse::<u16>()
        .with_context(|| format!("integer {raw:?} is out of range for u16"))
}

fn parse_strict_u32(raw: &str) -> Result<u32> {
    let trimmed = raw.trim();
    ensure!(
        !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit()),
        "invalid u32 integer {raw:?}; expected an unsigned decimal integer"
    );
    trimmed
        .parse::<u32>()
        .with_context(|| format!("integer {raw:?} is out of range for u32"))
}

fn parse_strict_f64(raw: &str) -> Result<f64> {
    let trimmed = raw.trim();
    ensure!(
        !trimmed.is_empty() && !trimmed.contains('_'),
        "invalid float {raw:?}"
    );
    let value: f64 = trimmed
        .parse()
        .with_context(|| format!("invalid float {raw:?}"))?;
    ensure!(value.is_finite(), "float {raw:?} must be finite");
    Ok(value)
}

fn is_pure_decimal_int(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn is_pure_decimal_float(text: &str) -> bool {
    let rest = text.strip_prefix('-').unwrap_or(text);
    let Some((int_part, frac_and_exp)) = rest.split_once('.') else {
        return false;
    };
    if int_part.is_empty() || !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let (frac_part, exp_part) = match frac_and_exp.split_once(['e', 'E']) {
        Some((frac, exp)) => (frac, Some(exp)),
        None => (frac_and_exp, None),
    };
    if frac_part.is_empty() || !frac_part.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    if let Some(exp) = exp_part {
        let exp_digits = exp.strip_prefix(['+', '-']).unwrap_or(exp);
        if exp_digits.is_empty() || !exp_digits.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    true
}

fn parse_conservative_auto(raw: &str) -> Result<BoundValue> {
    let trimmed = raw.trim();
    if trimmed == "true" {
        return Ok(BoundValue::Scalar(Value::from(true)));
    }
    if trimmed == "false" {
        return Ok(BoundValue::Scalar(Value::from(false)));
    }
    if is_pure_decimal_int(trimmed)
        && let Ok(int_val) = trimmed.parse::<i64>()
    {
        return Ok(BoundValue::Scalar(Value::from(int_val)));
    }
    if is_pure_decimal_float(trimmed)
        && let Ok(float_val) = trimmed.parse::<f64>()
        && float_val.is_finite()
    {
        return Ok(BoundValue::Scalar(Value::from(float_val)));
    }
    if trimmed.starts_with('[') {
        let parsed = parse_toml_literal(trimmed)?;
        let Value::Array(arr) = parsed else {
            bail!("expected a TOML array literal '[...]'");
        };
        return Ok(BoundValue::Scalar(Value::Array(arr)));
    }
    if trimmed.starts_with('{') {
        let parsed = parse_toml_literal(trimmed)?;
        let Value::InlineTable(inline) = parsed else {
            bail!("expected a TOML inline table literal '{{ ... }}'");
        };
        return Ok(BoundValue::Table(inline));
    }
    if trimmed.starts_with(['"', '\''])
        && let Ok(Value::String(s)) = trimmed.parse::<Value>()
    {
        return Ok(BoundValue::Scalar(Value::String(s)));
    }
    Ok(BoundValue::Scalar(Value::from(raw)))
}

fn parse_explicit_primitive(raw: &str, hint: ValueTypeHint) -> Result<Value> {
    match hint {
        ValueTypeHint::String => Ok(Value::from(raw)),
        ValueTypeHint::Int => Ok(Value::from(parse_strict_i64(raw)?)),
        ValueTypeHint::Float => Ok(Value::from(parse_strict_f64(raw)?)),
        ValueTypeHint::Bool => Ok(Value::from(parse_strict_bool(raw)?)),
        ValueTypeHint::Toml => parse_toml_literal(raw),
        ValueTypeHint::Json => {
            let json = parse_strict_json_non_null(raw)?;
            json_to_toml_value(json)
        }
        ValueTypeHint::Auto => unreachable!(),
    }
}

fn parse_strict_json_non_null(raw: &str) -> Result<JsonValue> {
    let parsed: JsonValue =
        serde_json::from_str(raw).with_context(|| format!("invalid JSON literal {raw:?}"))?;
    ensure!(
        !parsed.is_null(),
        "JSON null cannot be assigned as a TOML value; use `unset` or `patch` to remove a key"
    );
    Ok(parsed)
}

fn bind_dynamic_explicit(
    existing: Option<&Item>,
    raw: &str,
    op: AssignOp,
    hint: ValueTypeHint,
) -> Result<BoundValue> {
    if hint == ValueTypeHint::Json {
        let json = parse_strict_json_non_null(raw)?;
        return match op {
            AssignOp::Set => bind_json_dynamic(existing, json),
            AssignOp::Append | AssignOp::Remove => match json {
                JsonValue::Array(items) => {
                    let mut out = Vec::with_capacity(items.len());
                    for item in items {
                        out.push(json_to_toml_value(item)?);
                    }
                    Ok(BoundValue::ListElements(out))
                }
                single => Ok(BoundValue::ListElements(vec![json_to_toml_value(single)?])),
            },
        };
    }

    let parsed = parse_explicit_primitive(raw, hint)?;
    match op {
        AssignOp::Set => match parsed {
            Value::InlineTable(inline) => Ok(BoundValue::Table(inline)),
            other => Ok(BoundValue::Scalar(other)),
        },
        AssignOp::Append | AssignOp::Remove => match parsed {
            Value::Array(arr) => Ok(BoundValue::ListElements(arr.iter().cloned().collect())),
            other => Ok(BoundValue::ListElements(vec![other])),
        },
    }
}

fn bind_dynamic_array(existing_arr: &Array, raw: &str, op: AssignOp) -> Result<BoundValue> {
    match op {
        AssignOp::Set => {
            ensure!(
                raw.trim_start().starts_with('['),
                "replacing an existing array with '=' requires a TOML array literal '[...]'"
            );
            let Value::Array(arr) = parse_toml_literal(raw)? else {
                bail!("expected a TOML array literal '[...]'");
            };
            Ok(BoundValue::Scalar(Value::Array(arr)))
        }
        AssignOp::Append | AssignOp::Remove => {
            if raw.trim_start().starts_with('[') {
                let Value::Array(arr) = parse_toml_literal(raw)? else {
                    bail!("expected a TOML array literal '[...]'");
                };
                return Ok(BoundValue::ListElements(arr.iter().cloned().collect()));
            }
            // Inherit element type when existing array is homogeneous and non-empty.
            let elem = match homogeneous_element_type(existing_arr) {
                Some(ValueType::String) => Value::from(unquote_cli_string(raw)),
                Some(ValueType::Integer) => Value::from(parse_strict_i64(raw)?),
                Some(ValueType::Float) => Value::from(parse_strict_f64(raw)?),
                Some(ValueType::Boolean) => Value::from(parse_strict_bool(raw)?),
                _ => match parse_conservative_auto(raw)? {
                    BoundValue::Scalar(val) => val,
                    BoundValue::Table(inline) => Value::InlineTable(inline),
                    _ => bail!("unsupported array element value"),
                },
            };
            Ok(BoundValue::ListElements(vec![elem]))
        }
    }
}

fn homogeneous_element_type(arr: &Array) -> Option<ValueType> {
    let mut iter = arr.iter();
    let first = value_type_of_value(iter.next()?);
    if iter.all(|elem| value_type_of_value(elem) == first) {
        Some(first)
    } else {
        None
    }
}

fn bind_toml_to_schema(field_type: &FieldType, value: Value, op: AssignOp) -> Result<BoundValue> {
    match (field_type, op) {
        (FieldType::List(elem_ty), AssignOp::Set) => {
            let Value::Array(arr) = value else {
                bail!("expected an array for {}", field_type.display_name());
            };
            validate_array_elements(&arr, elem_ty)?;
            Ok(BoundValue::Scalar(Value::Array(arr)))
        }
        (FieldType::List(elem_ty), AssignOp::Append | AssignOp::Remove) => match value {
            Value::Array(arr) => {
                validate_array_elements(&arr, elem_ty)?;
                Ok(BoundValue::ListElements(arr.iter().cloned().collect()))
            }
            single => {
                validate_value_matches_schema(&single, elem_ty)?;
                Ok(BoundValue::ListElements(vec![single]))
            }
        },
        (FieldType::Table, AssignOp::Set) => {
            let Value::InlineTable(inline) = value else {
                bail!("expected a TOML table for table field");
            };
            Ok(BoundValue::Table(inline))
        }
        (FieldType::ArrayOfTables, AssignOp::Set) => {
            let Value::Array(arr) = value else {
                bail!("expected an array of tables");
            };
            Ok(BoundValue::ArrayOfTables(extract_inline_tables(arr)?))
        }
        (FieldType::ArrayOfTables, AssignOp::Append) => match value {
            Value::InlineTable(inline) => Ok(BoundValue::ArrayOfTables(vec![inline])),
            Value::Array(arr) => Ok(BoundValue::ArrayOfTables(extract_inline_tables(arr)?)),
            _ => bail!("expected a table or array of tables"),
        },
        (FieldType::ArrayOfTables, AssignOp::Remove) => {
            bail!("operator '-=' is not supported for array-of-tables fields")
        }
        (scalar_ty, AssignOp::Set) => {
            validate_value_matches_schema(&value, scalar_ty)?;
            Ok(BoundValue::Scalar(value))
        }
        (_, AssignOp::Append | AssignOp::Remove) => {
            bail!("list operators ('+=' / '-=') require a list field")
        }
    }
}

fn json_to_toml_value(json: JsonValue) -> Result<Value> {
    match json {
        JsonValue::Null => bail!("JSON null cannot be converted to a TOML value"),
        JsonValue::Bool(b) => Ok(Value::from(b)),
        JsonValue::Number(num) => {
            if let Some(i) = num.as_i64() {
                Ok(Value::from(i))
            } else if let Some(u) = num.as_u64() {
                let i = i64::try_from(u)
                    .with_context(|| format!("integer {u} exceeds TOML i64 range"))?;
                Ok(Value::from(i))
            } else if let Some(f) = num.as_f64() {
                ensure!(f.is_finite(), "float must be finite");
                Ok(Value::from(f))
            } else {
                bail!("unsupported JSON number {num}");
            }
        }
        JsonValue::String(s) => Ok(Value::from(s)),
        JsonValue::Array(items) => {
            let mut arr = Array::new();
            for item in items {
                arr.push(json_to_toml_value(item)?);
            }
            Ok(Value::Array(arr))
        }
        JsonValue::Object(obj) => Ok(Value::InlineTable(json_object_to_inline_table(obj)?)),
    }
}

fn json_object_to_inline_table(obj: JsonMap<String, JsonValue>) -> Result<InlineTable> {
    let mut inline = InlineTable::new();
    for (k, v) in obj {
        ensure!(
            !v.is_null(),
            "JSON null inside object key {k:?} cannot be converted to a TOML value"
        );
        inline.insert(&k, json_to_toml_value(v)?);
    }
    Ok(inline)
}

fn extract_inline_tables(arr: Array) -> Result<Vec<InlineTable>> {
    let mut tables = Vec::with_capacity(arr.len());
    for elem in arr.into_iter() {
        match elem {
            Value::InlineTable(inline) => tables.push(inline),
            other => bail!(
                "expected inline table element in array of tables, found {}",
                value_type_of_value(&other).as_str()
            ),
        }
    }
    Ok(tables)
}

fn validate_array_elements(arr: &Array, elem_ty: &FieldType) -> Result<()> {
    for elem in arr.iter() {
        validate_value_matches_schema(elem, elem_ty)?;
    }
    Ok(())
}

fn validate_value_matches_schema(value: &Value, field_type: &FieldType) -> Result<()> {
    match field_type {
        FieldType::String => ensure!(value.is_str(), "expected a string value"),
        FieldType::Enum(variants) => {
            let Some(text) = value.as_str() else {
                bail!("expected one of: {}", variants.join(", "));
            };
            ensure!(
                variants.contains(&text),
                "invalid value {text:?}; expected one of: {}",
                variants.join(", ")
            );
        }
        FieldType::Bool => ensure!(value.is_bool(), "expected a boolean value"),
        FieldType::U16 => {
            let n = value.as_integer().context("expected an integer (u16)")?;
            u16::try_from(n).context("integer is out of range for u16")?;
        }
        FieldType::U32 => {
            let n = value.as_integer().context("expected an integer (u32)")?;
            u32::try_from(n).context("integer is out of range for u32")?;
        }
        FieldType::F64 => {
            let ok = value.as_float().is_some_and(f64::is_finite) || value.is_integer();
            ensure!(ok, "expected a finite number (f64)");
        }
        FieldType::Custom(spec) => {
            let toml_val = edit_to_toml_value(value)?;
            (spec.validate_value)(&toml_val)?;
        }
        FieldType::List(inner) => {
            let arr = value.as_array().context("expected an array")?;
            validate_array_elements(arr, inner)?;
        }
        FieldType::Table => ensure!(value.is_inline_table(), "expected a table"),
        FieldType::ArrayOfTables => {
            let arr = value.as_array().context("expected an array of tables")?;
            ensure!(
                arr.iter().all(Value::is_inline_table),
                "expected an array of tables"
            );
        }
    }
    Ok(())
}

fn toml_to_edit_value(value: toml::Value) -> Result<Value> {
    match value {
        toml::Value::String(s) => Ok(Value::from(s)),
        toml::Value::Integer(i) => Ok(Value::from(i)),
        toml::Value::Float(f) => {
            ensure!(f.is_finite(), "float must be finite");
            Ok(Value::from(f))
        }
        toml::Value::Boolean(b) => Ok(Value::from(b)),
        toml::Value::Datetime(dt) => parse_toml_literal(&dt.to_string()),
        toml::Value::Array(items) => {
            let mut arr = Array::new();
            for item in items {
                arr.push(toml_to_edit_value(item)?);
            }
            Ok(Value::Array(arr))
        }
        toml::Value::Table(map) => {
            let mut inline = InlineTable::new();
            for (k, v) in map {
                inline.insert(&k, toml_to_edit_value(v)?);
            }
            Ok(Value::InlineTable(inline))
        }
    }
}

fn edit_to_toml_value(value: &Value) -> Result<toml::Value> {
    match value {
        Value::String(s) => Ok(toml::Value::String(s.value().clone())),
        Value::Integer(i) => Ok(toml::Value::Integer(*i.value())),
        Value::Float(f) => Ok(toml::Value::Float(*f.value())),
        Value::Boolean(b) => Ok(toml::Value::Boolean(*b.value())),
        Value::Datetime(dt) => dt
            .value()
            .to_string()
            .parse::<toml::Value>()
            .context("invalid TOML datetime literal"),
        Value::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for elem in arr.iter() {
                out.push(edit_to_toml_value(elem)?);
            }
            Ok(toml::Value::Array(out))
        }
        Value::InlineTable(inline) => {
            let mut map = toml::map::Map::new();
            for (k, v) in inline.iter() {
                map.insert(k.to_owned(), edit_to_toml_value(v)?);
            }
            Ok(toml::Value::Table(map))
        }
    }
}
