//! Canonical union of TCP port numbers and closed port ranges.
//!
//! Parses comma-separated `<PORT>` and `<START>-<END>` specs into sorted, merged,
//! non-overlapping, non-adjacent closed intervals stored as `(NonZeroU16, NonZeroU16)`.

use std::{fmt, num::NonZeroU16, str::FromStr};

use anyhow::{Context, Result};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use thiserror::Error;

use super::parse_nonzero_port;
use crate::local::managed::schema::{CustomFieldType, FieldType, SchemaNode, bind_auto_string};

/// Canonical set of non-zero TCP ports represented as sorted, merged closed intervals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortSet {
    ranges: Vec<(NonZeroU16, NonZeroU16)>,
}

impl PortSet {
    /// Returns `true` when this port set contains no ports.
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    /// Returns `true` when `port` falls within any interval of this set.
    pub fn contains(&self, port: u16) -> bool {
        let Some(port) = NonZeroU16::new(port) else {
            return false;
        };
        let index = self.ranges.partition_point(|&(start, _)| start <= port);
        index > 0 && port <= self.ranges[index - 1].1
    }

    /// Returns the canonical sorted, merged, non-adjacent closed intervals.
    pub fn ranges(&self) -> &[(NonZeroU16, NonZeroU16)] {
        &self.ranges
    }

    /// Iterates over every port in ascending order without duplicates.
    pub fn iter(&self) -> impl Iterator<Item = NonZeroU16> + '_ {
        self.ranges.iter().flat_map(|&(start, end)| {
            (start.get()..=end.get()).map(|port| {
                NonZeroU16::new(port).expect("PortSet intervals contain only non-zero ports")
            })
        })
    }
}

impl fmt::Display for PortSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, &(start, end)) in self.ranges.iter().enumerate() {
            if index > 0 {
                f.write_str(",")?;
            }
            if start == end {
                write!(f, "{start}")?;
            } else {
                write!(f, "{start}-{end}")?;
            }
        }
        Ok(())
    }
}

impl FromStr for PortSet {
    type Err = PortSetError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let mut intervals = Vec::new();
        for raw_segment in input.split(',') {
            let segment = raw_segment.trim();
            if segment.is_empty() {
                return Err(PortSetError::EmptySegment);
            }
            if let Some((raw_start, raw_end)) = segment.split_once('-') {
                let start = parse_nonzero_port(raw_start).ok_or_else(|| {
                    PortSetError::InvalidSegment {
                        segment: segment.to_owned(),
                    }
                })?;
                let end =
                    parse_nonzero_port(raw_end).ok_or_else(|| PortSetError::InvalidSegment {
                        segment: segment.to_owned(),
                    })?;
                if start > end {
                    return Err(PortSetError::InvertedRange {
                        start: start.get(),
                        end: end.get(),
                    });
                }
                intervals.push((start, end));
            } else {
                let port =
                    parse_nonzero_port(segment).ok_or_else(|| PortSetError::InvalidSegment {
                        segment: segment.to_owned(),
                    })?;
                intervals.push((port, port));
            }
        }

        intervals.sort_unstable();
        let mut merged: Vec<(NonZeroU16, NonZeroU16)> = Vec::with_capacity(intervals.len());
        for (start, end) in intervals {
            if let Some((_, current_end)) = merged.last_mut()
                && u32::from(start.get()) <= u32::from(current_end.get()) + 1
            {
                if end > *current_end {
                    *current_end = end;
                }
            } else {
                merged.push((start, end));
            }
        }

        Ok(Self { ranges: merged })
    }
}

/// Errors returned when parsing a [`PortSet`] specification.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PortSetError {
    #[error("port range specification contains an empty segment")]
    EmptySegment,
    #[error("invalid port or range segment {segment:?} (expected 1..=65535 or START-END)")]
    InvalidSegment { segment: String },
    #[error("port range start {start} exceeds end {end}")]
    InvertedRange { start: u16, end: u16 },
}

impl Serialize for PortSet {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for PortSet {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PortSetVisitor;

        impl de::Visitor<'_> for PortSetVisitor {
            type Value = PortSet;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a comma-separated port list or ranges (e.g. \"25565-28000,30000\")")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                value.parse().map_err(E::custom)
            }
        }

        deserializer.deserialize_str(PortSetVisitor)
    }
}

/// Schema descriptor for [`PortSet`], delegating validation directly to [`PortSet`]'s Serde
/// [`Deserialize`] / [`FromStr`] codec.
pub const PORT_SET_FIELD_TYPE: CustomFieldType = CustomFieldType {
    name: "port_set",
    enum_values: None,
    bind_auto: bind_auto_string,
    validate_value: validate_port_set_value,
};

impl SchemaNode for PortSet {
    fn field_type() -> FieldType {
        FieldType::Custom(&PORT_SET_FIELD_TYPE)
    }
}

fn validate_port_set_value(value: &toml::Value) -> Result<()> {
    PortSet::deserialize(value.clone())
        .context("expected a comma-separated port list or ranges (e.g. \"25565-28000,30000\")")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_duplicates_overlaps_and_adjacent_ranges_canonically() {
        let set: PortSet = " 30000 , 30001, 30002 , 30000-31000, 25565-28000, 28001, 65534-65535, 65535 "
            .parse()
            .unwrap();
        assert!(!set.is_empty());
        assert_eq!(set.to_string(), "25565-28001,30000-31000,65534-65535");
        assert!(set.contains(25565));
        assert!(set.contains(28001));
        assert!(!set.contains(28002));
        assert!(set.contains(30000));
        assert!(set.contains(65535));
        assert!(!set.contains(0));

        // Canonical serde round-trip preserves exact normalized representation.
        let json = serde_json::to_string(&set).unwrap();
        assert_eq!(json, "\"25565-28001,30000-31000,65534-65535\"");
        let decoded: PortSet = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, set);

        // Ascending deduplicated iteration over small merged ranges.
        let small: PortSet = "12, 10-11, 15, 11-12".parse().unwrap();
        let ports: Vec<u16> = small.iter().map(NonZeroU16::get).collect();
        assert_eq!(ports, vec![10, 11, 12, 15]);
        assert_eq!(small.to_string(), "10-12,15");
    }

    #[test]
    fn rejects_empty_zero_out_of_range_malformed_and_inverted_specs() {
        for empty in ["", "   ", ",30000", "30000,", "30000,,30001", "30000, ,30001"] {
            assert_eq!(
                empty.parse::<PortSet>(),
                Err(PortSetError::EmptySegment),
                "{empty:?}"
            );
        }

        for invalid in [
            "0",
            "0-100",
            "100-0",
            "65536",
            "65530-65536",
            "-1",
            "+30000",
            "30000-30001-30002",
            "30000 - 30001",
            "abc",
            "30000-abc",
            "30000-",
            "-30000",
        ] {
            assert!(
                matches!(invalid.parse::<PortSet>(), Err(PortSetError::InvalidSegment { .. })),
                "{invalid:?}"
            );
        }

        assert_eq!(
            "30010-30000".parse::<PortSet>(),
            Err(PortSetError::InvertedRange {
                start: 30010,
                end: 30000,
            })
        );
    }
}
