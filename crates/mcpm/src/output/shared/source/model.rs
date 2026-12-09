//! Single source of truth for remote mod source and identification JSON wire specifications,
//! stable labels, and shared file-match Console rendering.

use std::io::{self, Write};

use kacco::operations::mods::identification::{CacheCoverage, QueryStatus};
use kacco_lib::source::{FileHash, FileMatch, MatchedFileRole, ReleaseType};

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{StableLabel, ToJson},
};

/// Stable JSON wire specifications shared across remote source, identification, mod cache, and
/// `mcpm-tools cache` outputs.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug, Clone)]
        #![json(serialize_only)]

        /// Hex-encoded file checksum shared across source file and identification JSON payloads.
        pub(crate) struct FileHash {
            algorithm: #[serde(rename_all = "snake_case")] enum {
                Sha1,
                Sha256,
                Sha512,
                Md5,
            },
            value: String,
        }

        /// Role of a matched file within a remote source publication (`primary` or `additional`).
        #[serde(rename_all = "snake_case")]
        pub(crate) enum MatchedFileRole {
            Primary,
            Additional,
        }

        /// Verified remote source file match shared by `mods cache`, `cache info/list`, and
        /// `cache refresh ident`.
        pub(crate) struct FileMatch {
            source: String,
            project_id: String,
            file_id: String,
            filename: String,
            size: u64,
            role: MatchedFileRole,
            hashes: [FileHash],
        }

        /// Overall or source-identification query status (`success`, `partial_failed`, `failed`).
        #[serde(rename_all = "snake_case")]
        pub(crate) enum QueryStatus {
            Success,
            PartialFailed,
            Failed,
        }

        /// Cache hit coverage across queried sources (`all`, `partial`, `none`).
        #[serde(rename_all = "snake_case")]
        pub(crate) enum CacheCoverage {
            All,
            Partial,
            None,
        }

        /// Release channel of a remote project file (`release`, `beta`, `alpha`, `unknown`).
        #[serde(rename_all = "snake_case")]
        pub(crate) enum ReleaseType {
            Release,
            Beta,
            Alpha,
            Unknown,
        }
    }

    impl JsonOutput for FileHash {}
    impl JsonOutput for MatchedFileRole {}
    impl JsonOutput for FileMatch {}
    impl JsonOutput for QueryStatus {}
    impl JsonOutput for CacheCoverage {}
    impl JsonOutput for ReleaseType {}
}

impl StableLabel for MatchedFileRole {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Additional => "additional",
        }
    }
}

impl StableLabel for QueryStatus {
    fn stable_label(&self) -> &'static str {
        self.as_str()
    }
}

impl StableLabel for CacheCoverage {
    fn stable_label(&self) -> &'static str {
        self.as_str()
    }
}

impl StableLabel for ReleaseType {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::Beta => "beta",
            Self::Alpha => "alpha",
            Self::Unknown => "unknown",
        }
    }
}

impl ToJson for FileHash {
    type Spec = json::FileHash;

    fn to_json(&self) -> Self::Spec {
        use json::file_hash::Algorithm;

        match self {
            Self::Sha1(value) => json::FileHash {
                algorithm: Algorithm::Sha1,
                value: value.clone(),
            },
            Self::Sha256(value) => json::FileHash {
                algorithm: Algorithm::Sha256,
                value: value.clone(),
            },
            Self::Sha512(value) => json::FileHash {
                algorithm: Algorithm::Sha512,
                value: value.clone(),
            },
            Self::Md5(value) => json::FileHash {
                algorithm: Algorithm::Md5,
                value: value.clone(),
            },
        }
    }
}

impl ToJson for MatchedFileRole {
    type Spec = json::MatchedFileRole;

    fn to_json(&self) -> Self::Spec {
        match self {
            Self::Primary => json::MatchedFileRole::Primary,
            Self::Additional => json::MatchedFileRole::Additional,
        }
    }
}

impl ToJson for FileMatch {
    type Spec = json::FileMatch;

    fn to_json(&self) -> Self::Spec {
        json::FileMatch {
            source: self.reference.project.source.0.clone(),
            project_id: self.reference.project.id.0.clone(),
            file_id: self.reference.id.0.clone(),
            filename: self.filename.clone(),
            size: self.size,
            role: self.role.to_json(),
            hashes: self.hashes.iter().map(ToJson::to_json).collect(),
        }
    }
}

impl ToJson for QueryStatus {
    type Spec = json::QueryStatus;

    fn to_json(&self) -> Self::Spec {
        match self {
            Self::Success => json::QueryStatus::Success,
            Self::PartialFailed => json::QueryStatus::PartialFailed,
            Self::Failed => json::QueryStatus::Failed,
        }
    }
}

impl ToJson for CacheCoverage {
    type Spec = json::CacheCoverage;

    fn to_json(&self) -> Self::Spec {
        match self {
            Self::All => json::CacheCoverage::All,
            Self::Partial => json::CacheCoverage::Partial,
            Self::None => json::CacheCoverage::None,
        }
    }
}

impl ToJson for ReleaseType {
    type Spec = json::ReleaseType;

    fn to_json(&self) -> Self::Spec {
        match self {
            Self::Release => json::ReleaseType::Release,
            Self::Beta => json::ReleaseType::Beta,
            Self::Alpha => json::ReleaseType::Alpha,
            Self::Unknown => json::ReleaseType::Unknown,
        }
    }
}

/// Renders one labeled `Key: value` line with consistent muted label styling.
pub(crate) fn write_match_field(
    out: &mut ConsoleWriter<'_>,
    label: &str,
    rendered: &str,
    style: &OutputStyle,
) -> io::Result<()> {
    writeln!(out, "{}{rendered}", style.muted(format!("{label}: ")))
}

/// Renders a source match header (`Source:`) and/or file details (`Project ID`, `File ID`,
/// `Filename`, `Size`, `Role`) using pure UI primitives.
pub(crate) fn write_file_match_console(
    out: &mut ConsoleWriter<'_>,
    source: &str,
    file: Option<&FileMatch>,
    show_source: bool,
    show_details: bool,
    style: &OutputStyle,
) -> io::Result<()> {
    if show_source {
        write_match_field(out, "Source", &style.source(source, &text(source)), style)?;
    }
    if show_details && let Some(file) = file {
        write_match_field(
            out,
            "Project ID",
            &style.important(text(&file.reference.project.id.0)),
            style,
        )?;
        write_match_field(
            out,
            "File ID",
            &style.secondary(text(&file.reference.id.0)),
            style,
        )?;
        write_match_field(out, "Filename", &style.primary(text(&file.filename)), style)?;
        write_match_field(
            out,
            "Size",
            &style.muted(format!("{} bytes", file.size)),
            style,
        )?;
        write_match_field(out, "Role", &style.muted(file.role.stable_label()), style)?;
    }
    Ok(())
}
