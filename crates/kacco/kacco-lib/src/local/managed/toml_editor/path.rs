//! TOML dotted key path parsing, formatting, and schema shortcut normalization.

// Imports

use anyhow::{Context, Result, ensure};
use toml_edit::Key;

use super::super::schema::ConfigSchema;

/// Parses a standard TOML dotted key path uniquely via `toml_edit::Key::parse`.
pub fn parse_key_path(key: &str) -> Result<Vec<String>> {
    let trimmed = key.trim();
    ensure!(!trimmed.is_empty(), "configuration key must not be empty");
    let parsed = Key::parse(trimmed).with_context(|| format!("invalid TOML key path {key:?}"))?;
    ensure!(!parsed.is_empty(), "configuration key must not be empty");
    Ok(parsed
        .into_iter()
        .map(|part| part.get().to_owned())
        .collect())
}

/// Formats one TOML key segment using `toml_edit`'s canonical quoting rules without decor.
pub fn format_key_segment(segment: &str) -> String {
    let key = Key::new(segment);
    key.display_repr().into_owned()
}

/// Formats a sequence of key segments into a canonical TOML dotted path suitable for round-trip
/// parsing with [`parse_key_path`].
pub fn format_key_path<S: AsRef<str>>(segments: &[S]) -> String {
    segments
        .iter()
        .map(|segment| format_key_segment(segment.as_ref()))
        .collect::<Vec<_>>()
        .join(".")
}

/// Normalizes a user-supplied key (expanding strict-schema shortcuts when applicable) and parses
/// it into canonical TOML path segments plus their canonical dotted representation.
pub fn normalize_key_path(
    raw_key: &str,
    schema: Option<&ConfigSchema>,
) -> Result<(Vec<String>, String)> {
    let trimmed = raw_key.trim();
    ensure!(!trimmed.is_empty(), "configuration key must not be empty");
    let effective = if let Some(schema) = schema {
        schema
            .normalize_shortcut(trimmed)?
            .unwrap_or_else(|| trimmed.to_owned())
    } else {
        trimmed.to_owned()
    };
    let segments = parse_key_path(&effective)?;
    let canonical = format_key_path(&segments);
    Ok((segments, canonical))
}
