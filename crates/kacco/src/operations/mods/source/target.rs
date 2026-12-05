//! Parsing and validation of provider-qualified remote project targets.

use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::Configuration;

/// Parsed `[<source>:]<project>` remote project target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectTarget {
    pub raw: String,
    pub source: Option<String>,
    pub project: String,
}

impl ProjectTarget {
    /// Validates target fields received over the wire or constructed directly.
    pub fn validate(&self) -> Result<(), TargetSpecError> {
        if self.raw.is_empty() {
            return Err(TargetSpecError::Empty);
        }
        validate_project(self.source.as_deref(), &self.project)
    }
}

impl FromStr for ProjectTarget {
    type Err = TargetSpecError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let (source, project) = parse_prefix(input);
        let target = Self {
            raw: input.into(),
            source,
            project,
        };
        target.validate()?;
        Ok(target)
    }
}

/// Errors in a remote project target.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TargetSpecError {
    #[error("project target cannot be empty")]
    Empty,
    #[error("unknown source {name:?}; expected modrinth or curseforge")]
    UnknownSource { name: String },
    #[error("invalid {label} {value:?}")]
    InvalidSegment { label: &'static str, value: String },
}

pub(super) fn parse_prefix(input: &str) -> (Option<String>, String) {
    match input.split_once(':') {
        Some((source, project)) => (Some(source.into()), project.into()),
        None => (None, input.into()),
    }
}

pub(super) fn validate_project(source: Option<&str>, project: &str) -> Result<(), TargetSpecError> {
    if let Some(name) = source
        && !Configuration::is_known_source_id(name)
    {
        return Err(TargetSpecError::UnknownSource { name: name.into() });
    }
    validate_segment(project, "project")
}

pub(crate) fn validate_segment(
    value: &str,
    label: &'static str,
) -> std::result::Result<(), TargetSpecError> {
    let valid = !value.is_empty()
        && value != "."
        && value != ".."
        && !value.chars().any(|ch| {
            ch.is_whitespace()
                || ch.is_control()
                || matches!(ch, '/' | '\\' | '?' | '#' | ':' | '@')
        });
    if !valid {
        return Err(TargetSpecError::InvalidSegment {
            label,
            value: value.to_owned(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::mods::source::validate_unique_sources;

    #[test]
    fn canonical_selection_accepts_unusable_credentials_and_rejects_duplicates() {
        let validate = |names: &[&str]| {
            validate_unique_sources(
                &names
                    .iter()
                    .copied()
                    .map(Configuration::from)
                    .collect::<Vec<_>>(),
            )
        };
        assert!(validate(&[]).is_err());
        assert!(validate(&["unknown"]).is_err());
        for names in [
            ["curseforge", "curseforge@secret"],
            ["modrinth", "modrinth"],
        ] {
            let error = validate(&names).unwrap_err().to_string();
            assert!(error.contains("select each source only once"));
            assert!(!error.contains("secret"));
        }
        let descriptions = validate(&["modrinth", "curseforge@"]).unwrap();
        assert_eq!(
            descriptions
                .iter()
                .map(|d| d.display_name())
                .collect::<Vec<_>>(),
            ["Modrinth", "CurseForge"]
        );
    }

    #[test]
    fn parses_project_targets_and_rejects_invalid_segments() {
        for (raw, source, project) in [
            ("sodium", None, "sodium"),
            ("modrinth:sodium", Some("modrinth"), "sodium"),
            ("curseforge:238222", Some("curseforge"), "238222"),
        ] {
            let target: ProjectTarget = raw.parse().unwrap();
            assert_eq!(
                (
                    target.raw.as_str(),
                    target.source.as_deref(),
                    target.project.as_str()
                ),
                (raw, source, project)
            );
        }
        assert_eq!("".parse::<ProjectTarget>(), Err(TargetSpecError::Empty));
        for name in ["other", ""] {
            assert_eq!(
                format!("{name}:sodium").parse::<ProjectTarget>(),
                Err(TargetSpecError::UnknownSource { name: name.into() })
            );
        }
        for project in [
            "", ".", "..", "a b", "a/b", "a\\b", "a:b", "a@b", "a?b", "a#b", "a\0b",
        ] {
            assert_eq!(
                format!("modrinth:{project}").parse::<ProjectTarget>(),
                Err(TargetSpecError::InvalidSegment {
                    label: "project",
                    value: project.into()
                })
            );
        }
    }
}
