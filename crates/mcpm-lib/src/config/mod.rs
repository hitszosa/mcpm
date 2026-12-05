//! Shared configuration value codecs (durations, binary byte sizes, tilde paths, and schema versions).
//!
//! Domain configuration structs remain owned by their respective modules; this module provides
//! the canonical scalar parsers and Serde adapters shared across configuration files without
//! performing implicit filesystem reads.

use std::{
    fmt,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;
use url::Url;

/// Canonical HTTP `User-Agent` when no custom override is configured.
pub const DEFAULT_USER_AGENT: &str = concat!(
    env!("CARGO_PKG_NAME"),
    "/",
    env!("CARGO_PKG_VERSION"),
    " (+",
    env!("CARGO_PKG_REPOSITORY"),
    ")"
);

/// Upper bound accepted for human duration strings (365 days).
pub const MAX_DURATION: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// Validates a configuration file's `version` field against `expected`.
pub fn ensure_version(actual: u32, expected: u32, kind: &str) -> Result<()> {
    ensure!(
        actual == expected,
        "unsupported {kind} configuration version {actual}; expected {expected}"
    );
    Ok(())
}

/// Validates that `raw` is a well-formed HTTP(S) URL with a host, optionally rejecting query/fragment.
pub fn validate_http_url(raw: &str, label: &str, reject_query: bool) -> Result<Url> {
    let url = Url::parse(raw).with_context(|| format!("invalid {label} URL {raw:?}"))?;
    ensure!(
        matches!(url.scheme(), "http" | "https") && url.host_str().is_some(),
        "{label} must be an HTTP(S) URL: {raw:?}"
    );
    if reject_query {
        ensure!(
            url.query().is_none() && url.fragment().is_none(),
            "{label} cannot contain a query or fragment: {raw:?}"
        );
    }
    Ok(url)
}

/// Expands a leading `~` or `~/...` (and `~\...` on Windows) against the current user's home
/// directory, leaving all other relative or absolute paths untouched.
pub fn expand_tilde(path: &Path) -> Result<PathBuf> {
    let Some(raw) = path.to_str() else {
        return Ok(path.to_path_buf());
    };
    if raw == "~" {
        return dirs::home_dir().context("cannot locate the user's home directory");
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        let home = dirs::home_dir().context("cannot locate the user's home directory")?;
        return Ok(if rest.is_empty() {
            home
        } else {
            home.join(rest)
        });
    }
    #[cfg(windows)]
    if let Some(rest) = raw.strip_prefix(r"~\") {
        let home = dirs::home_dir().context("cannot locate the user's home directory")?;
        return Ok(if rest.is_empty() {
            home
        } else {
            home.join(rest)
        });
    }
    Ok(path.to_path_buf())
}

// region: Duration parsing & Serde adapters

/// Parses a duration string composed of integer segments with units `ms`, `s`, `m`, `h`, or `d`
/// (for example `"500ms"`, `"5s"`, `"10m"`, `"1h30m"`, or `"0s"`).
pub fn parse_duration(input: &str) -> Result<Duration, DurationParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(DurationParseError::Empty);
    }

    let bytes = trimmed.as_bytes();
    let mut index = 0;
    let mut total_ms: u128 = 0;

    while index < bytes.len() {
        let num_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index == num_start {
            return Err(DurationParseError::InvalidSyntax {
                input: input.to_owned(),
            });
        }
        let value: u128 =
            trimmed[num_start..index]
                .parse()
                .map_err(|_| DurationParseError::Overflow {
                    input: input.to_owned(),
                })?;

        let unit_start = index;
        while index < bytes.len() && bytes[index].is_ascii_alphabetic() {
            index += 1;
        }
        let unit = &trimmed[unit_start..index];
        let unit_ms: u128 = match unit {
            "ms" => 1,
            "s" => 1_000,
            "m" => 60 * 1_000,
            "h" => 60 * 60 * 1_000,
            "d" => 24 * 60 * 60 * 1_000,
            _ => {
                return Err(DurationParseError::UnknownUnit {
                    input: input.to_owned(),
                    unit: unit.to_owned(),
                });
            }
        };

        let segment_ms = value
            .checked_mul(unit_ms)
            .ok_or_else(|| DurationParseError::Overflow {
                input: input.to_owned(),
            })?;
        total_ms =
            total_ms
                .checked_add(segment_ms)
                .ok_or_else(|| DurationParseError::Overflow {
                    input: input.to_owned(),
                })?;
    }

    let secs = u64::try_from(total_ms / 1_000).map_err(|_| DurationParseError::Overflow {
        input: input.to_owned(),
    })?;
    let millis = (total_ms % 1_000) as u32;
    let duration = Duration::new(secs, millis * 1_000_000);
    if duration > MAX_DURATION {
        return Err(DurationParseError::Overflow {
            input: input.to_owned(),
        });
    }
    Ok(duration)
}

/// Formats a millisecond-granular [`Duration`] using compact `ms`/`s`/`m` segments.
pub fn format_duration(duration: Duration) -> String {
    let total_ms = duration.as_millis();
    if total_ms == 0 {
        return "0s".to_owned();
    }
    if total_ms % 1_000 != 0 {
        return format!("{total_ms}ms");
    }
    let secs = duration.as_secs();
    if secs % 60 == 0 && secs >= 60 && secs < 3_600 {
        return format!("{}m", secs / 60);
    }
    format!("{secs}s")
}

#[derive(Debug, Error)]
pub enum DurationParseError {
    #[error("duration string must not be empty")]
    Empty,
    #[error("invalid duration {input:?}; expected segments like \"5s\", \"10m\", or \"1h30m\"")]
    InvalidSyntax { input: String },
    #[error(
        "unknown duration unit {unit:?} in {input:?}; supported units are ms, s, m, h, d"
    )]
    UnknownUnit { input: String, unit: String },
    #[error("duration {input:?} is too large")]
    Overflow { input: String },
}

/// Serde adapter for [`Duration`] fields allowing zero (`"0s"`).
pub mod duration_string {
    use super::*;

    pub fn serialize<S: Serializer>(value: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format_duration(*value))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        let raw = String::deserialize(deserializer)?;
        parse_duration(&raw).map_err(serde::de::Error::custom)
    }
}

/// Serde adapter for [`Duration`] fields that must be strictly greater than zero.
pub mod positive_duration {
    use super::*;

    pub fn serialize<S: Serializer>(value: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format_duration(*value))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        let raw = String::deserialize(deserializer)?;
        let parsed = parse_duration(&raw).map_err(serde::de::Error::custom)?;
        if parsed.is_zero() {
            return Err(serde::de::Error::custom("duration must be greater than zero"));
        }
        Ok(parsed)
    }
}

/// Serde adapter for `Option<Duration>` fields whose `Some` value must be strictly positive.
pub mod option_positive_duration {
    use super::*;

    pub fn serialize<S: Serializer>(
        value: &Option<Duration>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(duration) => serializer.serialize_some(&format_duration(*duration)),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Duration>, D::Error> {
        let raw = Option::<String>::deserialize(deserializer)?;
        raw.map(|text| {
            let parsed = parse_duration(&text).map_err(serde::de::Error::custom)?;
            if parsed.is_zero() {
                return Err(serde::de::Error::custom("duration must be greater than zero"));
            }
            Ok(parsed)
        })
        .transpose()
    }
}

// endregion

// region: ByteSize

/// Binary byte count deserializable from human size strings (`"1MiB"`, `"8256KiB"`, `"64B"`)
/// or non-negative integer byte literals.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ByteSize(pub u64);

impl ByteSize {
    pub const fn new(bytes: u64) -> Self {
        Self(bytes)
    }

    pub const fn as_u64(self) -> u64 {
        self.0
    }

    pub fn as_usize(self) -> Result<usize> {
        usize::try_from(self.0).context("configured byte size exceeds platform address space")
    }
}

impl fmt::Display for ByteSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const GIB: u64 = 1024 * 1024 * 1024;
        const MIB: u64 = 1024 * 1024;
        const KIB: u64 = 1024;
        let bytes = self.0;
        if bytes != 0 && bytes % GIB == 0 {
            write!(f, "{}GiB", bytes / GIB)
        } else if bytes != 0 && bytes % MIB == 0 {
            write!(f, "{}MiB", bytes / MIB)
        } else if bytes != 0 && bytes % KIB == 0 {
            write!(f, "{}KiB", bytes / KIB)
        } else {
            write!(f, "{bytes}B")
        }
    }
}

/// Parses a binary byte size string (`B`, `K`/`KiB`, `M`/`MiB`, `G`/`GiB`, `T`/`TiB`).
pub fn parse_byte_size(input: &str) -> Result<ByteSize, ByteSizeParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ByteSizeParseError::Empty);
    }
    let split = trimmed
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(trimmed.len());
    if split == 0 {
        return Err(ByteSizeParseError::InvalidSyntax {
            input: input.to_owned(),
        });
    }
    let count: u64 = trimmed[..split]
        .parse()
        .map_err(|_| ByteSizeParseError::Overflow {
            input: input.to_owned(),
        })?;
    let unit = trimmed[split..].trim();
    let multiplier: u64 = match unit.to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kb" | "kib" => 1024,
        "m" | "mb" | "mib" => 1024 * 1024,
        "g" | "gb" | "gib" => 1024 * 1024 * 1024,
        "t" | "tb" | "tib" => 1024_u64 * 1024 * 1024 * 1024,
        _ => {
            return Err(ByteSizeParseError::UnknownUnit {
                input: input.to_owned(),
                unit: unit.to_owned(),
            });
        }
    };
    let bytes = count
        .checked_mul(multiplier)
        .ok_or_else(|| ByteSizeParseError::Overflow {
            input: input.to_owned(),
        })?;
    Ok(ByteSize(bytes))
}

impl Serialize for ByteSize {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for ByteSize {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Integer(u64),
            Text(String),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Integer(bytes) => Ok(Self(bytes)),
            Raw::Text(text) => parse_byte_size(&text).map_err(serde::de::Error::custom),
        }
    }
}

#[derive(Debug, Error)]
pub enum ByteSizeParseError {
    #[error("byte size string must not be empty")]
    Empty,
    #[error("invalid byte size {input:?}; expected values like \"1MiB\", \"8256KiB\", or 1048576")]
    InvalidSyntax { input: String },
    #[error("unknown byte size unit {unit:?} in {input:?}; supported units are B, KiB, MiB, GiB, TiB")]
    UnknownUnit { input: String, unit: String },
    #[error("byte size {input:?} overflows u64")]
    Overflow { input: String },
}

// endregion

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_and_byte_size_round_trip() {
        assert_eq!(parse_duration("0s").unwrap(), Duration::ZERO);
        assert_eq!(parse_duration("20ms").unwrap(), Duration::from_millis(20));
        assert_eq!(
            parse_duration("1h30m5s").unwrap(),
            Duration::from_secs(5405)
        );
        assert!(parse_duration("366d").is_err());

        assert_eq!(parse_byte_size("1MiB").unwrap(), ByteSize(1024 * 1024));
        assert_eq!(
            parse_byte_size("8256KiB").unwrap(),
            ByteSize(8 * 1024 * 1024 + 64 * 1024)
        );
        assert_eq!(ByteSize(8 * 1024 * 1024).to_string(), "8MiB");
        assert_eq!(
            ByteSize(8 * 1024 * 1024 + 64 * 1024).to_string(),
            "8256KiB"
        );
    }
}
