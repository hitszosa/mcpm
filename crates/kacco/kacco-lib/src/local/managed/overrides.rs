//! Generic typed, ordered configuration overrides backed by `#[derive(ConfigFields)]`.

use std::{collections::HashSet, fmt, marker::PhantomData};

use anyhow::{Context, Result, bail, ensure};
use serde::{
    Deserialize, Serialize,
    de::{DeserializeOwned, value::StrDeserializer},
};
use toml::Value;

use super::schema::{
    join_schema_segments, parse_literal_path_segments, resolve_unique_shortcut,
    scan_quoted_toml_segment_end,
};

/// Launch-only or initialization overrides validated against a [`ConfigFields`] schema `C`.
/// Scalars are unique; list operations preserve their input order.
#[derive(Serialize)]
#[serde(transparent)]
pub struct ConfigurationOverrides<C> {
    operations: Vec<Operation>,
    #[serde(skip)]
    scalars: HashSet<String>,
    #[serde(skip)]
    _marker: PhantomData<fn() -> C>,
}

impl<C> fmt::Debug for ConfigurationOverrides<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConfigurationOverrides")
            .field("operations", &self.operations)
            .field("scalars", &self.scalars)
            .finish()
    }
}

impl<C> Clone for ConfigurationOverrides<C> {
    fn clone(&self) -> Self {
        Self {
            operations: self.operations.clone(),
            scalars: self.scalars.clone(),
            _marker: PhantomData,
        }
    }
}

impl<C> Default for ConfigurationOverrides<C> {
    fn default() -> Self {
        Self {
            operations: Vec::new(),
            scalars: HashSet::new(),
            _marker: PhantomData,
        }
    }
}

impl<C: ConfigFields> ConfigurationOverrides<C> {
    /// Parses `key=value`, `key:=value`, `key+value`, or `key+=value` using `C`'s field type.
    pub fn parse(&mut self, assignment: &str) -> Result<()> {
        self.parse_assignment(assignment, false)
    }

    /// Parses the same operations as [`Self::parse`], also accepting a unique shortcut name.
    pub fn parse_with_aliases(&mut self, assignment: &str) -> Result<()> {
        self.parse_assignment(assignment, true)
    }

    pub fn is_empty(&self) -> bool {
        self.operations.is_empty()
    }

    /// Resolves `key` to its canonical TOML field path in `C` when it names a concrete field.
    pub fn canonical_field_path(key: &str) -> Option<String> {
        resolve_field::<C>(key).ok().map(|(path, _)| path)
    }

    /// Returns `true` if `key` resolves to a concrete field declared on `C`.
    pub fn has_field(key: &str) -> bool {
        Self::canonical_field_path(key).is_some()
    }

    /// Returns true if a scalar override for canonical field `key` was explicitly provided.
    pub fn contains_scalar(&self, key: &str) -> bool {
        if let Ok(segments) = parse_literal_path_segments(key) {
            let refs: Vec<&str> = segments.iter().map(String::as_str).collect();
            self.scalars.contains(&join_schema_segments(&refs))
        } else {
            self.scalars.contains(key)
        }
    }

    fn parse_assignment(&mut self, assignment: &str, aliases: bool) -> Result<()> {
        let boundary = find_assignment_boundary(assignment)?;
        let (key, rest) = assignment.split_at(boundary);
        let (mode, raw) = if let Some(raw) = rest.strip_prefix(":=") {
            (Mode::ReplaceList, raw)
        } else if let Some(raw) = rest.strip_prefix('+') {
            (Mode::AppendList, raw.strip_prefix('=').unwrap_or(raw))
        } else {
            (
                Mode::Assign,
                rest.strip_prefix('=')
                    .context("expected := after override key")?,
            )
        };
        if aliases
            && Self::canonical_field_path(key).is_none()
            && let Some(path) = Self::resolve_shortcut(key)?
        {
            return self.parse_field(&path, raw, mode, false);
        }
        self.parse_field(key, raw, mode, false)
    }

    /// Adds a single CLI operand without interpreting quotes or array syntax in string values.
    pub fn set_shortcut(&mut self, key: &str, value: &str) -> Result<()> {
        self.parse_field(key, value, Mode::Assign, true)
    }

    /// Adds a typed convenience option through the same field and duplicate checks.
    pub fn set(&mut self, key: &str, value: impl Serialize) -> Result<()> {
        let (canonical_key, field) = resolve_field::<C>(key)?;
        self.push(&canonical_key, Value::try_from(value)?, Mode::Assign, field)
    }

    /// Returns candidate CLI shortcuts declared on `C`; frontends filter against their command tree.
    pub fn shortcuts() -> Vec<ConfigurationShortcut> {
        shortcuts_for::<C>()
    }

    /// Resolves a single-word CLI shortcut (long name or single-character short name) to its
    /// unique canonical field path in `C`, returning `Ok(None)` when unmatched and an error when
    /// ambiguous.
    pub fn resolve_shortcut(name: &str) -> Result<Option<String>> {
        let mut candidates = Vec::new();
        C::visit_shortcuts(&mut Vec::new(), &mut |path, field| {
            candidates.push((join_schema_segments(path), field.command, field.command_short));
        });
        resolve_unique_shortcut(
            name,
            candidates
                .iter()
                .map(|(path, command, short)| (path.as_str(), *command, *short)),
        )
    }

    fn parse_field(&mut self, key: &str, raw: &str, mode: Mode, shortcut: bool) -> Result<()> {
        let (canonical_key, field) = resolve_field::<C>(key)?;
        let value = if field.list && raw.is_empty() && matches!(mode, Mode::ReplaceList) {
            Value::Array(Vec::new())
        } else {
            (field.parse)(raw, shortcut)
                .with_context(|| format!("invalid override {canonical_key}"))?
        };
        self.push(&canonical_key, value, mode, field)
    }

    fn push(&mut self, key: &str, value: Value, mode: Mode, field: Field) -> Result<()> {
        ensure!(
            field.list || matches!(mode, Mode::Assign),
            "list operator requires a list field: {key}"
        );
        let value = if field.list && !value.is_array() {
            Value::Array(vec![value])
        } else {
            value
        };
        field
            .check_value(&value)
            .with_context(|| format!("invalid override {key}"))?;
        ensure!(
            field.list || self.scalars.insert(key.into()),
            "configuration key overridden more than once: {key}"
        );
        self.operations.push(Operation {
            key: key.into(),
            value,
            mode,
        });
        Ok(())
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.operations
            .iter()
            .map(|operation| operation.key.as_str())
    }

    /// Applies all recorded operations to `config` in their exact input order.
    pub fn apply(&self, config: &mut C) -> Result<()> {
        for Operation { key, value, mode } in &self.operations {
            let segments = parse_literal_path_segments(key)
                .with_context(|| format!("invalid override {key}"))?;
            let refs: Vec<&str> = segments.iter().map(String::as_str).collect();
            config
                .apply_field(&refs, value, *mode)
                .with_context(|| format!("invalid override {key}"))?;
        }
        Ok(())
    }

    /// Alias of [`Self::apply`] for explicit generic call sites.
    pub fn apply_to(&self, target: &mut C) -> Result<()> {
        self.apply(target)
    }
}

impl<'de, C: ConfigFields> Deserialize<'de> for ConfigurationOverrides<C> {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let operations = Vec::<Operation>::deserialize(deserializer)?;
        let mut overrides = Self::default();
        for Operation { key, value, mode } in operations {
            let (canonical_key, field) = resolve_field::<C>(&key)
                .map_err(|err| serde::de::Error::custom(format!("{err:#}")))?;
            overrides
                .push(&canonical_key, value, mode, field)
                .map_err(|err| serde::de::Error::custom(format!("{err:#}")))?;
        }
        Ok(overrides)
    }
}

/// Enumerates all CLI shortcuts declared across any [`ConfigFields`] schema `C`.
pub fn shortcuts_for<C: ConfigFields>() -> Vec<ConfigurationShortcut> {
    let mut fields = Vec::new();
    C::visit_shortcuts(&mut Vec::new(), &mut |path, field| {
        fields.push(ConfigurationShortcut {
            path: join_schema_segments(path),
            command: field.command,
            command_short: field.command_short,
            help: field.help,
            list: field.list,
        });
    });
    fields
}

/// A candidate launch shortcut declared next to its configuration field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigurationShortcut {
    pub path: String,
    pub command: Option<&'static str>,
    pub command_short: Option<char>,
    pub help: &'static str,
    pub list: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Operation {
    key: String,
    value: Value,
    mode: Mode,
}

/// Assignment operator kind for a configuration override.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum Mode {
    Assign,
    ReplaceList,
    AppendList,
}

fn resolve_field<C: ConfigFields>(key: &str) -> Result<(String, Field)> {
    let segments = parse_literal_path_segments(key)
        .with_context(|| format!("invalid configuration field path: {key}"))?;
    let refs: Vec<&str> = segments.iter().map(String::as_str).collect();
    let field = C::field(&refs).with_context(|| format!("unknown configuration field: {key}"))?;
    Ok((join_schema_segments(&refs), field))
}

fn find_assignment_boundary(assignment: &str) -> Result<usize> {
    let bytes = assignment.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'"' | b'\'' => {
                index = scan_quoted_toml_segment_end(bytes, index).with_context(|| {
                    format!("unterminated quoted key segment in override {assignment:?}")
                })?;
            }
            b'=' | b'+' | b':' => return Ok(index),
            _ => index += 1,
        }
    }
    bail!("override requires key=value, key:=value or key+value")
}

/// Field lookup, enumeration, and assignment emitted by `#[derive(ConfigFields)]`.
pub trait ConfigFields {
    fn field(segments: &[&str]) -> Option<Field>;
    fn apply_field(&mut self, segments: &[&str], value: &Value, mode: Mode) -> Result<()>;
    fn visit_shortcuts(
        prefix: &mut Vec<&'static str>,
        visitor: &mut dyn FnMut(&[&'static str], Field),
    );
}

/// Typed field descriptor produced by [`ConfigFields`].
pub struct Field {
    command: Option<&'static str>,
    command_short: Option<char>,
    help: &'static str,
    list: bool,
    parse: fn(&str, bool) -> Result<Value>,
    check: fn(&Value) -> Result<()>,
}

impl Field {
    pub fn of<T: FieldValue>(
        command: Option<&'static str>,
        command_short: Option<char>,
        help: &'static str,
    ) -> Self {
        Self {
            command,
            command_short,
            help,
            list: T::LIST,
            parse: T::parse,
            check: T::check,
        }
    }

    pub fn check_value(&self, value: &Value) -> Result<()> {
        (self.check)(value)
    }
}

/// Value parsing, validation, and application contract for leaf fields in [`ConfigFields`].
pub trait FieldValue {
    const LIST: bool = false;
    fn parse(raw: &str, shortcut: bool) -> Result<Value>;
    fn check(value: &Value) -> Result<()>;
    fn apply(&mut self, value: &Value, mode: Mode) -> Result<()>;
}

impl<T: Scalar> FieldValue for Option<T> {
    fn parse(raw: &str, shortcut: bool) -> Result<Value> {
        T::parse(raw, shortcut)
    }

    fn check(value: &Value) -> Result<()> {
        T::check(value)
    }

    fn apply(&mut self, value: &Value, _: Mode) -> Result<()> {
        *self = Some(T::decode(value)?);
        Ok(())
    }
}

impl<T: Scalar> FieldValue for Vec<T> {
    const LIST: bool = true;

    fn parse(raw: &str, shortcut: bool) -> Result<Value> {
        if !shortcut && raw.trim_start().starts_with('[') {
            let value = raw.parse::<Value>()?;
            ensure!(value.is_array(), "expected a TOML array");
            return Ok(value);
        }
        T::parse(raw, shortcut)
    }

    fn check(value: &Value) -> Result<()> {
        value
            .as_array()
            .context("expected an array")?
            .iter()
            .try_for_each(T::check)
    }

    fn apply(&mut self, value: &Value, mode: Mode) -> Result<()> {
        let values = value.as_array().context("expected an array")?;
        if matches!(mode, Mode::ReplaceList) {
            self.clear();
        }
        self.reserve(values.len());
        for value in values {
            self.push(T::decode(value)?);
        }
        Ok(())
    }
}

/// Scalar leaf type supported by [`FieldValue`] for `Option<T>` and `Vec<T>` fields.
pub trait Scalar: Sized {
    fn parse(raw: &str, _shortcut: bool) -> Result<Value> {
        Ok(raw.parse()?)
    }

    fn check(value: &Value) -> Result<()> {
        Self::decode(value).map(|_| ())
    }

    fn decode(value: &Value) -> Result<Self>;
}

/// Parses a string scalar for named Serde enums implementing [`Scalar`].
pub(crate) fn parse_named_scalar(raw: &str, shortcut: bool) -> Result<Value> {
    <String as Scalar>::parse(raw, shortcut)
}

/// Decodes a string-named Serde enum from a TOML value.
pub(crate) fn decode_named_scalar<T: DeserializeOwned>(value: &Value) -> Result<T> {
    let name = value.as_str().context("expected a string name")?;
    Ok(T::deserialize(StrDeserializer::<serde::de::value::Error>::new(name))?)
}

macro_rules! direct_value {
    ($($ty:ty),+ $(,)?) => {$(
        impl FieldValue for $ty {
            fn parse(raw: &str, shortcut: bool) -> Result<Value> {
                <Self as Scalar>::parse(raw, shortcut)
            }
            fn check(value: &Value) -> Result<()> {
                <Self as Scalar>::check(value)
            }
            fn apply(&mut self, value: &Value, _: Mode) -> Result<()> {
                *self = Self::decode(value)?;
                Ok(())
            }
        }
    )+};
}

direct_value!(String, u32);

impl Scalar for String {
    fn parse(raw: &str, shortcut: bool) -> Result<Value> {
        if !shortcut
            && raw.trim_start().starts_with(['"', '\''])
            && let Ok(value @ Value::String(_)) = raw.parse()
        {
            return Ok(value);
        }
        Ok(Value::String(raw.into()))
    }

    fn check(value: &Value) -> Result<()> {
        ensure!(value.is_str(), "expected a string");
        Ok(())
    }

    fn decode(value: &Value) -> Result<Self> {
        Ok(value.as_str().context("expected a string")?.to_owned())
    }
}

impl Scalar for bool {
    fn decode(value: &Value) -> Result<Self> {
        value.as_bool().context("expected a boolean")
    }
}

macro_rules! unsigned_value {
    ($($ty:ty),+ $(,)?) => {$(
        impl Scalar for $ty {
            fn decode(value: &Value) -> Result<Self> {
                let integer = value.as_integer().context("expected an integer")?;
                Self::try_from(integer).with_context(|| format!("integer is out of range for {}", stringify!($ty)))
            }
        }
    )+};
}

unsigned_value!(u16, u32);

impl Scalar for f64 {
    fn decode(value: &Value) -> Result<Self> {
        value
            .as_float()
            .or_else(|| value.as_integer().map(|integer| integer as f64))
            .context("expected a number")
    }
}
