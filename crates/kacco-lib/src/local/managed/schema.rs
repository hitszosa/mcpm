//! Pure abstract configuration schema metadata, dynamic map lookup, and shortcut normalization.
//!
//! Domain types implement [`SchemaNode`] in their owning module (either via `#[derive(ConfigSchema)]`
//! or manually using [`FieldType::Custom`] backed by their single authoritative Serde/parser codec).
//! This module intentionally imports zero domain types and zero `toml_edit` CST types.

// Imports

use std::{collections::BTreeMap, fmt};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

/// Static behavior descriptor provided by a custom leaf type in its owning module.
///
/// Decouples schema introspection and value binding from concrete domain types while delegating
/// validation to each type's single authoritative codec via standard [`toml::Value`].
///
/// Callers in `toml_editor` always run [`Self::validate_value`] after [`Self::bind_auto`] as well
/// as on explicit `--type toml` / `--type json` / `patch` values, so `bind_auto` only converts raw
/// CLI text into a candidate [`toml::Value`] and `validate_value` remains the single validation gate.
pub struct CustomFieldType {
    /// Human-readable type label emitted in `config schema` (e.g. `"port_policy"`, `"duration"`).
    pub name: &'static str,
    /// Optional list of allowed symbolic values shown in `config schema` (e.g. `exit_matchers`).
    pub enum_values: Option<&'static [&'static str]>,
    /// Converts raw CLI `set` text (under `--type auto`) into a candidate [`toml::Value`].
    pub bind_auto: fn(&str) -> Result<toml::Value>,
    /// Authoritative validator executed for every bound [`toml::Value`] (delegating to the type's
    /// sole Serde `Deserialize` / parser codec).
    pub validate_value: fn(&toml::Value) -> Result<()>,
}

impl fmt::Debug for CustomFieldType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CustomFieldType")
            .field("name", &self.name)
            .field("enum_values", &self.enum_values)
            .finish()
    }
}

/// Canonical field value type used by schema-driven binding and `config schema` output.
#[derive(Debug, Clone)]
pub enum FieldType {
    String,
    Bool,
    U16,
    U32,
    F64,
    Enum(&'static [&'static str]),
    List(Box<FieldType>),
    Table,
    ArrayOfTables,
    Custom(&'static CustomFieldType),
}

impl PartialEq for FieldType {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::String, Self::String)
            | (Self::Bool, Self::Bool)
            | (Self::U16, Self::U16)
            | (Self::U32, Self::U32)
            | (Self::F64, Self::F64)
            | (Self::Table, Self::Table)
            | (Self::ArrayOfTables, Self::ArrayOfTables) => true,
            (Self::Enum(a), Self::Enum(b)) => a == b,
            (Self::List(a), Self::List(b)) => a == b,
            (Self::Custom(a), Self::Custom(b)) => {
                a.name == b.name && a.enum_values == b.enum_values
            }
            _ => false,
        }
    }
}

impl Eq for FieldType {}

impl FieldType {
    /// Human-readable type label emitted in `config schema` output.
    pub fn display_name(&self) -> String {
        match self {
            Self::String => "string".to_owned(),
            Self::Bool => "boolean".to_owned(),
            Self::U16 => "u16".to_owned(),
            Self::U32 => "u32".to_owned(),
            Self::F64 => "f64".to_owned(),
            Self::Enum(_) => "enum".to_owned(),
            Self::List(inner) => format!("list<{}>", inner.display_name()),
            Self::Table => "table".to_owned(),
            Self::ArrayOfTables => "array_of_tables".to_owned(),
            Self::Custom(spec) => spec.name.to_owned(),
        }
    }

    /// Returns allowed symbolic values derived solely from this [`FieldType`], or `None`.
    pub fn enum_values(&self) -> Option<Vec<String>> {
        match self {
            Self::Enum(values) => Some(values.iter().map(|value| (*value).to_owned()).collect()),
            Self::Custom(spec) => spec
                .enum_values
                .map(|values| values.iter().map(|value| (*value).to_owned()).collect()),
            _ => None,
        }
    }
}

/// Complete schema descriptor for one configuration field, wildcard map leaf, or array-of-tables
/// item field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldSchema {
    pub path: String,
    pub field_type: FieldType,
    /// `true` when required across all applicable variants (all of `available_for` if set, or
    /// unconditionally when `available_for` is `None`).
    pub required: bool,
    /// Variant subset in which this field is required when it is only conditionally required within
    /// a broader [`Self::available_for`] set (e.g. `entry.mainClass`: required in `["class"]`,
    /// optional in `"module"`).
    pub required_for: Option<Vec<String>>,
    pub read_only: bool,
    pub shortcut: Option<String>,
    pub shortcut_short: Option<char>,
    /// Variant modes in which this field is valid (e.g. `["simple", "backoff"]`, `["jar"]`,
    /// `["managed"]`); `None` when unconditionally valid.
    pub available_for: Option<Vec<String>>,
    pub description: String,
}

impl FieldSchema {
    /// Converts this internal descriptor into a wire-serializable [`SchemaFieldInfo`], deriving
    /// `enum_values` solely from [`Self::field_type`].
    pub fn to_info(&self) -> SchemaFieldInfo {
        SchemaFieldInfo {
            path: self.path.clone(),
            field_type: self.field_type.display_name(),
            required: self.required,
            required_for: self.required_for.clone(),
            read_only: self.read_only,
            shortcut: self.shortcut.clone(),
            shortcut_short: self.shortcut_short,
            enum_values: self.field_type.enum_values(),
            available_for: self.available_for.clone(),
            description: self.description.clone(),
        }
    }
}

/// Wire-serializable field metadata returned by `config.schema`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaFieldInfo {
    pub path: String,
    pub field_type: String,
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_for: Option<Vec<String>>,
    pub read_only: bool,
    pub shortcut: Option<String>,
    pub shortcut_short: Option<char>,
    pub enum_values: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_for: Option<Vec<String>>,
    pub description: String,
}

/// Lookup result for a concrete TOML key path against a [`ConfigSchema`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedField {
    pub field_type: FieldType,
    pub read_only: bool,
}

/// Read-only schema container for one configuration file type.
pub struct ConfigSchema {
    pub strict: bool,
    pub fields: Vec<FieldSchema>,
    lookup: fn(&[&str]) -> Option<ResolvedField>,
}

impl ConfigSchema {
    /// Builds a strict schema directly from a [`SchemaNode`] root struct.
    pub fn of<T: SchemaNode>() -> Self {
        let mut fields = Vec::new();
        T::collect_fields("", "", false, &mut fields);
        Self {
            strict: true,
            fields,
            lookup: T::lookup_path,
        }
    }

    /// Builds a non-strict dynamic schema for external formats (`velocity.toml`, `server.properties`).
    pub fn dynamic() -> Self {
        Self {
            strict: false,
            fields: Vec::new(),
            lookup: |_| None,
        }
    }

    /// Resolves a parsed TOML path against this schema (including wildcard map entries).
    pub fn lookup_path(&self, segments: &[&str]) -> Option<ResolvedField> {
        (self.lookup)(segments)
    }

    /// Normalizes a single-word CLI shortcut (e.g. `port`, `p`, `gc`, `G`) to its canonical field
    /// path when `raw_key` is not already a direct schema path.
    pub fn normalize_shortcut(&self, raw_key: &str) -> Result<Option<String>> {
        if !self.strict || raw_key.is_empty() {
            return Ok(None);
        }
        if let Ok(segments) = parse_literal_path_segments(raw_key) {
            let refs: Vec<&str> = segments.iter().map(String::as_str).collect();
            if self.lookup_path(&refs).is_some() {
                return Ok(None);
            }
        }
        resolve_unique_shortcut(
            raw_key,
            self.fields.iter().map(|field| {
                (
                    field.path.as_str(),
                    field.shortcut.as_deref(),
                    field.shortcut_short,
                )
            }),
        )
    }

    /// Returns schema fields filtered by an optional path prefix, concrete dynamic map path,
    /// array-of-tables item prefix, or shortcut name.
    ///
    /// Parses TOML-quoted segments, wildcard map segments (`cluster.servers.lobby.port` matches
    /// `cluster.servers.*.port`), and array-of-tables notation (`restart_on`, `restart_on[]`,
    /// `restart_on[].delay`) consistently with [`Self::lookup_path`] and [`Self::normalize_shortcut`].
    pub fn filter_fields(&self, prefix: Option<&str>) -> Result<Vec<SchemaFieldInfo>> {
        let Some(raw_prefix) = prefix.map(str::trim).filter(|value| !value.is_empty()) else {
            return Ok(self.fields.iter().map(FieldSchema::to_info).collect());
        };
        let normalized = self
            .normalize_shortcut(raw_prefix)?
            .unwrap_or_else(|| raw_prefix.to_owned());
        let query_tokens = parse_schema_path_tokens(&normalized)?;
        Ok(self
            .fields
            .iter()
            .filter(|field| {
                parse_schema_path_tokens(&field.path)
                    .is_ok_and(|field_tokens| query_matches_field(&query_tokens, &field_tokens))
            })
            .map(FieldSchema::to_info)
            .collect())
    }
}

/// Trait implemented by `#[derive(ConfigSchema)]` structs, unit enums, built-in leaf/map types,
/// and domain-owned custom configuration types.
pub trait SchemaNode {
    fn field_type() -> FieldType;

    fn is_container() -> bool {
        false
    }

    fn collect_fields(
        _prefix: &str,
        _parent_doc: &str,
        _parent_read_only: bool,
        _out: &mut Vec<FieldSchema>,
    ) {
    }

    fn lookup_path(segments: &[&str]) -> Option<ResolvedField> {
        segments.is_empty().then(|| ResolvedField {
            field_type: Self::field_type(),
            read_only: false,
        })
    }
}

/// Resolves a single-word CLI shortcut (long name or single-character short name) to a unique
/// canonical configuration path, reporting ambiguity when multiple fields share the same shortcut.
pub(crate) fn resolve_unique_shortcut<'a>(
    raw: &str,
    candidates: impl IntoIterator<Item = (&'a str, Option<&'a str>, Option<char>)>,
) -> Result<Option<String>> {
    let short = raw.chars().next().filter(|ch| ch.len_utf8() == raw.len());
    let mut matches = Vec::new();
    for (path, command, command_short) in candidates {
        if command == Some(raw) || short.is_some_and(|ch| command_short == Some(ch)) {
            matches.push(path.to_owned());
        }
    }
    match matches.len() {
        0 => Ok(None),
        1 => Ok(matches.pop()),
        _ => bail!(
            "ambiguous configuration shortcut {raw:?}; use one of: {}",
            matches.join(", ")
        ),
    }
}

/// Joins a parent schema prefix with a literal child key segment, quoting non-bare TOML keys
/// (including literal `"*"`) so schema paths round-trip unambiguously.
pub fn join_schema_path(prefix: &str, segment: &str) -> String {
    let encoded = format_schema_segment(segment);
    if prefix.is_empty() {
        encoded
    } else {
        format!("{prefix}.{encoded}")
    }
}

/// Joins a slice of literal key segments into a canonical schema/override path, quoting any
/// non-bare TOML key segments so every path round-trips unambiguously.
pub fn join_schema_segments(segments: &[&str]) -> String {
    let mut path = String::new();
    for segment in segments {
        path = join_schema_path(&path, segment);
    }
    path
}

/// Joins a parent schema prefix with a dynamic map wildcard segment (`*`).
pub fn join_wildcard_path(prefix: &str) -> String {
    if prefix.is_empty() {
        "*".to_owned()
    } else {
        format!("{prefix}.*")
    }
}

/// Joins an array-of-tables parent prefix with an item field segment (`<prefix>[].<segment>`).
pub fn join_array_item_path(prefix: &str, segment: &str) -> String {
    let encoded = format_schema_segment(segment);
    if prefix.is_empty() {
        format!("[].{encoded}")
    } else {
        format!("{prefix}[].{encoded}")
    }
}

fn is_bare_toml_key(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn format_schema_segment(segment: &str) -> String {
    if is_bare_toml_key(segment) {
        segment.to_owned()
    } else {
        toml::Value::String(segment.to_owned()).to_string()
    }
}

/// Unquotes a quoted TOML string literal or returns `raw` verbatim when unquoted.
///
/// Shared by string-based [`CustomFieldType::bind_auto`] implementations and the TOML binder.
pub fn unquote_cli_string(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with(['"', '\''])
        && let Ok(toml::Value::String(text)) = trimmed.parse::<toml::Value>()
    {
        return text;
    }
    raw.to_owned()
}

/// Parses a raw CLI TOML literal into a [`toml::Value`] for custom structured binders.
pub fn parse_cli_toml_value(raw: &str) -> Result<toml::Value> {
    raw.trim()
        .parse::<toml::Value>()
        .with_context(|| format!("invalid TOML literal {raw:?}"))
}

/// Shared [`CustomFieldType::bind_auto`] converter for string-encoded custom types (validation is
/// enforced centrally by the binder via [`CustomFieldType::validate_value`]).
pub fn bind_auto_string(raw: &str) -> Result<toml::Value> {
    Ok(toml::Value::String(unquote_cli_string(raw)))
}

impl SchemaNode for String {
    fn field_type() -> FieldType {
        FieldType::String
    }
}

impl SchemaNode for bool {
    fn field_type() -> FieldType {
        FieldType::Bool
    }
}

impl SchemaNode for u16 {
    fn field_type() -> FieldType {
        FieldType::U16
    }
}

impl SchemaNode for u32 {
    fn field_type() -> FieldType {
        FieldType::U32
    }
}

impl SchemaNode for f64 {
    fn field_type() -> FieldType {
        FieldType::F64
    }
}

impl<T: SchemaNode> SchemaNode for Option<T> {
    fn field_type() -> FieldType {
        T::field_type()
    }

    fn is_container() -> bool {
        T::is_container()
    }

    fn collect_fields(
        prefix: &str,
        parent_doc: &str,
        parent_read_only: bool,
        out: &mut Vec<FieldSchema>,
    ) {
        T::collect_fields(prefix, parent_doc, parent_read_only, out);
    }

    fn lookup_path(segments: &[&str]) -> Option<ResolvedField> {
        T::lookup_path(segments)
    }
}

impl<T: SchemaNode> SchemaNode for Vec<T> {
    fn field_type() -> FieldType {
        FieldType::List(Box::new(T::field_type()))
    }
}

impl<V: SchemaNode> SchemaNode for BTreeMap<String, V> {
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
        let wildcard = join_wildcard_path(prefix);
        if V::is_container() {
            V::collect_fields(&wildcard, parent_doc, parent_read_only, out);
        } else {
            out.push(FieldSchema {
                path: wildcard,
                field_type: V::field_type(),
                required: false,
                required_for: None,
                read_only: parent_read_only,
                shortcut: None,
                shortcut_short: None,
                available_for: None,
                description: parent_doc.to_owned(),
            });
        }
    }

    fn lookup_path(segments: &[&str]) -> Option<ResolvedField> {
        let Some((_key, rest)) = segments.split_first() else {
            return Some(ResolvedField {
                field_type: FieldType::Table,
                read_only: false,
            });
        };
        V::lookup_path(rest)
    }
}

// --- Structured Schema Path Tokenization & Prefix Matching ---

#[derive(Debug, PartialEq, Eq)]
enum PathToken {
    Key(String),
    Wildcard,
    ArrayItem,
}

fn query_matches_field(query: &[PathToken], field: &[PathToken]) -> bool {
    if query.len() > field.len() {
        return false;
    }
    query.iter().zip(field.iter()).all(|(q, f)| match (q, f) {
        (PathToken::Key(a), PathToken::Key(b)) => a == b,
        (PathToken::Wildcard, PathToken::Wildcard)
        | (PathToken::Key(_), PathToken::Wildcard)
        | (PathToken::Wildcard, PathToken::Key(_)) => true,
        (PathToken::ArrayItem, PathToken::ArrayItem) => true,
        _ => false,
    })
}

/// Parses a concrete dotted TOML key path into literal decoded key segments, rejecting wildcard
/// (`*`) and array-item (`[]`) markers.
pub(crate) fn parse_literal_path_segments(input: &str) -> Result<Vec<String>> {
    let tokens = parse_schema_path_tokens(input)?;
    let mut segments = Vec::with_capacity(tokens.len());
    for token in tokens {
        match token {
            PathToken::Key(segment) => segments.push(segment),
            PathToken::Wildcard | PathToken::ArrayItem => {
                bail!("configuration field path {input:?} must name concrete keys")
            }
        }
    }
    Ok(segments)
}

/// Advances past a TOML single- or double-quoted string literal starting at `start`, returning
/// the byte index immediately after the closing quote (or `None` if unterminated).
pub(crate) fn scan_quoted_toml_segment_end(bytes: &[u8], start: usize) -> Option<usize> {
    let quote = *bytes.get(start)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let mut index = start + 1;
    let mut escaped = false;
    while index < bytes.len() {
        let byte = bytes[index];
        if quote == b'"' && escaped {
            escaped = false;
        } else if quote == b'"' && byte == b'\\' {
            escaped = true;
        } else if byte == quote {
            return Some(index + 1);
        }
        index += 1;
    }
    None
}

/// Tokenizes a schema path or user filter prefix supporting TOML quoted segments, `*` map
/// wildcards, and `[]` array-of-tables item markers without depending on `toml_edit`.
fn parse_schema_path_tokens(input: &str) -> Result<Vec<PathToken>> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut index = 0usize;
    let mut tokens = Vec::new();

    while index < len {
        while index < len && matches!(bytes[index], b' ' | b'\t') {
            index += 1;
        }
        ensure!(index < len, "trailing separator in schema path {input:?}");

        if tokens.is_empty() && index + 1 < len && bytes[index] == b'[' && bytes[index + 1] == b']' {
            tokens.push(PathToken::ArrayItem);
            index += 2;
            while index < len && matches!(bytes[index], b' ' | b'\t') {
                index += 1;
            }
            if index < len {
                ensure!(
                    bytes[index] == b'.',
                    "unexpected character {:?} in schema path {input:?}",
                    input[index..].chars().next().unwrap()
                );
                index += 1;
                ensure!(index < len, "trailing '.' in schema path {input:?}");
            }
            continue;
        }

        let token = match bytes[index] {
            b'"' | b'\'' => {
                let start = index;
                index = scan_quoted_toml_segment_end(bytes, start).with_context(|| {
                    format!("unterminated quoted key segment in schema path {input:?}")
                })?;
                let literal = &input[start..index];
                let parsed: toml::Value = literal
                    .parse()
                    .with_context(|| format!("invalid quoted key segment in schema path {input:?}"))?;
                let toml::Value::String(decoded) = parsed else {
                    bail!("invalid quoted key segment in schema path {input:?}");
                };
                PathToken::Key(decoded)
            }
            _ => {
                let start = index;
                while index < len && bytes[index] != b'.' && bytes[index] != b'[' {
                    index += 1;
                }
                let raw = input[start..index].trim_matches([' ', '\t']);
                ensure!(!raw.is_empty(), "empty segment in schema path {input:?}");
                if raw == "*" {
                    PathToken::Wildcard
                } else {
                    ensure!(
                        is_bare_toml_key(raw),
                        "invalid bare TOML key segment {raw:?} in schema path {input:?}; quote keys containing special characters"
                    );
                    PathToken::Key(raw.to_owned())
                }
            }
        };
        tokens.push(token);

        while index < len && matches!(bytes[index], b' ' | b'\t') {
            index += 1;
        }
        if index + 1 < len && bytes[index] == b'[' && bytes[index + 1] == b']' {
            tokens.push(PathToken::ArrayItem);
            index += 2;
            while index < len && matches!(bytes[index], b' ' | b'\t') {
                index += 1;
            }
        }
        if index < len {
            ensure!(
                bytes[index] == b'.',
                "unexpected character {:?} in schema path {input:?}",
                input[index..].chars().next().unwrap()
            );
            index += 1;
            ensure!(index < len, "trailing '.' in schema path {input:?}");
        }
    }

    ensure!(!tokens.is_empty(), "schema path must not be empty");
    Ok(tokens)
}
