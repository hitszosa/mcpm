//! Unified output contract for `mcpmc check` (`Console` and `JSON` only).

// Imports

use std::io::{self, Write};

use kacco_exec::error::ErrorReport;
use kacco_lib::local::mc::client::{
    CheckOptionValue, CheckOptions, CheckProblem, CheckReport, CheckTarget, FileCheckStatus,
};

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson, json as gateway},
};

/// Supported output modes for `mcpmc check` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Overall verification state for one client version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckState {
    Intact,
    Unverified,
    Failed,
}

impl CheckState {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Intact => "intact",
            Self::Unverified => "unverified",
            Self::Failed => "failed",
        }
    }
}

/// Frontend-owned verification policy decoupled from `kacco_lib`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckMode {
    Size,
    Hash,
    Skip,
}

impl CheckMode {
    pub(crate) const fn from_backend(mode: CheckOptionValue) -> Self {
        match mode {
            CheckOptionValue::Size => Self::Size,
            CheckOptionValue::Hash => Self::Hash,
            CheckOptionValue::Skip => Self::Skip,
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Size => "size",
            Self::Hash => "hash",
            Self::Skip => "skip",
        }
    }

    pub(crate) const fn unverified_reason(self) -> &'static str {
        match self {
            Self::Size => "no size metadata",
            Self::Hash => "no SHA-1 metadata",
            Self::Skip => "skipped",
        }
    }
}

/// Snapshot of all five verification category policies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CheckOptionsView {
    pub(crate) libraries: CheckMode,
    pub(crate) assets: CheckMode,
    pub(crate) asset_index: CheckMode,
    pub(crate) version_jar: CheckMode,
    pub(crate) logging: CheckMode,
}

impl CheckOptionsView {
    pub(crate) const fn from_backend(options: CheckOptions) -> Self {
        Self {
            libraries: CheckMode::from_backend(options.libraries),
            assets: CheckMode::from_backend(options.assets),
            asset_index: CheckMode::from_backend(options.asset_index),
            version_jar: CheckMode::from_backend(options.version_jar),
            logging: CheckMode::from_backend(options.logging),
        }
    }
}

/// Aggregated file and issue counts for one version report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CheckSummary {
    pub(crate) files: usize,
    pub(crate) verified: usize,
    pub(crate) unverified: usize,
    pub(crate) failed: usize,
    pub(crate) issues: usize,
}

/// Resource target category shared across issues and unverified files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetKind {
    Version,
    VersionJar,
    Logging,
    Library,
    AssetIndex,
    AssetObject,
}

/// Structured target descriptor for a checked resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckTargetView {
    pub(crate) kind: TargetKind,
    pub(crate) name: Option<String>,
    pub(crate) classifier: Option<String>,
}

impl CheckTargetView {
    pub(crate) fn from_backend(target: &CheckTarget) -> Self {
        match target {
            CheckTarget::Version => Self {
                kind: TargetKind::Version,
                name: None,
                classifier: None,
            },
            CheckTarget::VersionJar => Self {
                kind: TargetKind::VersionJar,
                name: None,
                classifier: None,
            },
            CheckTarget::Logging { id } => Self {
                kind: TargetKind::Logging,
                name: Some(id.clone()),
                classifier: None,
            },
            CheckTarget::Library { name, classifier } => Self {
                kind: TargetKind::Library,
                name: Some(name.clone()),
                classifier: classifier.clone(),
            },
            CheckTarget::AssetIndex { id } => Self {
                kind: TargetKind::AssetIndex,
                name: Some(id.clone()),
                classifier: None,
            },
            CheckTarget::AssetObject { name } => Self {
                kind: TargetKind::AssetObject,
                name: Some(name.clone()),
                classifier: None,
            },
        }
    }

    /// Human-readable target label shared by Interactive and Plain Console renderers.
    pub(crate) fn label(&self) -> String {
        match self.kind {
            TargetKind::Version => "version".to_owned(),
            TargetKind::VersionJar => "version JAR".to_owned(),
            TargetKind::Logging => {
                format!("logging config {}", self.name.as_deref().unwrap_or(""))
            }
            TargetKind::Library => match (&self.name, &self.classifier) {
                (Some(name), Some(classifier)) => format!("library {name} ({classifier})"),
                (Some(name), None) => format!("library {name}"),
                (None, _) => "library".to_owned(),
            },
            TargetKind::AssetIndex => {
                format!("asset index {}", self.name.as_deref().unwrap_or(""))
            }
            TargetKind::AssetObject => format!("asset {}", self.name.as_deref().unwrap_or("")),
        }
    }
}

/// Exhaustive frontend mapping over all 12 backend [`CheckProblem`] variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IssueKind {
    Path,
    Version,
    RootMismatch,
    Io,
    MissingFile,
    NotAFile,
    SizeMismatch,
    HashMismatch,
    InvalidChecksum,
    Library,
    Assets,
    MissingMetadata,
}

impl IssueKind {
    pub(crate) const fn from_backend(problem: &CheckProblem) -> Self {
        match problem {
            CheckProblem::Path { .. } => Self::Path,
            CheckProblem::Version { .. } => Self::Version,
            CheckProblem::RootMismatch { .. } => Self::RootMismatch,
            CheckProblem::Io { .. } => Self::Io,
            CheckProblem::MissingFile => Self::MissingFile,
            CheckProblem::NotAFile => Self::NotAFile,
            CheckProblem::SizeMismatch { .. } => Self::SizeMismatch,
            CheckProblem::HashMismatch { .. } => Self::HashMismatch,
            CheckProblem::InvalidChecksum { .. } => Self::InvalidChecksum,
            CheckProblem::Library { .. } => Self::Library,
            CheckProblem::Assets { .. } => Self::Assets,
            CheckProblem::MissingMetadata { .. } => Self::MissingMetadata,
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Path => "path",
            Self::Version => "version",
            Self::RootMismatch => "root_mismatch",
            Self::Io => "io",
            Self::MissingFile => "missing_file",
            Self::NotAFile => "not_a_file",
            Self::SizeMismatch => "size_mismatch",
            Self::HashMismatch => "hash_mismatch",
            Self::InvalidChecksum => "invalid_checksum",
            Self::Library => "library",
            Self::Assets => "assets",
            Self::MissingMetadata => "missing_metadata",
        }
    }
}

/// One structured verification failure embedded in both Console and JSON reports.
#[derive(Debug, Clone)]
pub(crate) struct CheckIssueView {
    pub(crate) target: CheckTargetView,
    pub(crate) path: Option<String>,
    pub(crate) kind: IssueKind,
    pub(crate) message: String,
    pub(crate) causes: Vec<String>,
}

/// One file that could not be verified under the requested policy.
#[derive(Debug, Clone)]
pub(crate) struct UnverifiedFileView {
    pub(crate) target: CheckTargetView,
    pub(crate) path: String,
    pub(crate) mode: CheckMode,
    pub(crate) reason: &'static str,
}

/// Single source of truth for one client version's check report across Console and JSON.
#[derive(Debug, Clone)]
pub(crate) struct VersionReport {
    pub(crate) version: String,
    pub(crate) state: CheckState,
    pub(crate) intact: bool,
    pub(crate) options: CheckOptionsView,
    pub(crate) summary: CheckSummary,
    pub(crate) issues: Vec<CheckIssueView>,
    pub(crate) unverified: Vec<UnverifiedFileView>,
}

impl VersionReport {
    pub(crate) fn from_backend(report: &CheckReport) -> Self {
        let state = if report.is_intact() {
            CheckState::Intact
        } else if report.has_errors() {
            CheckState::Failed
        } else {
            CheckState::Unverified
        };
        let verified = report
            .files
            .iter()
            .filter(|file| file.status == FileCheckStatus::Verified)
            .count();
        let failed = report
            .files
            .iter()
            .filter(|file| file.status == FileCheckStatus::Failed)
            .count();
        let unverified_count = report.unverified_count();

        let issues = report
            .issues
            .iter()
            .map(|issue| {
                let captured = ErrorReport::capture_std(&issue.problem);
                CheckIssueView {
                    target: CheckTargetView::from_backend(&issue.target),
                    path: issue
                        .path
                        .as_ref()
                        .map(|path| path.to_string_lossy().into_owned()),
                    kind: IssueKind::from_backend(&issue.problem),
                    message: captured.message,
                    causes: captured.causes,
                }
            })
            .collect();

        let unverified = report
            .files
            .iter()
            .filter(|file| file.status == FileCheckStatus::Unverified)
            .map(|file| {
                let mode = CheckMode::from_backend(file.mode);
                UnverifiedFileView {
                    target: CheckTargetView::from_backend(&file.target),
                    path: file.path.to_string_lossy().into_owned(),
                    mode,
                    reason: mode.unverified_reason(),
                }
            })
            .collect();

        Self {
            version: report.version.clone(),
            state,
            intact: report.is_intact(),
            options: CheckOptionsView::from_backend(report.options),
            summary: CheckSummary {
                files: report.files.len(),
                verified,
                unverified: unverified_count,
                failed,
                issues: report.issues.len(),
            },
            issues,
            unverified,
        }
    }

    pub(crate) fn from_load_error(
        version: String,
        options: CheckOptions,
        error: &anyhow::Error,
    ) -> Self {
        let captured = ErrorReport::capture(error);
        Self {
            version,
            state: CheckState::Failed,
            intact: false,
            options: CheckOptionsView::from_backend(options),
            summary: CheckSummary {
                files: 0,
                verified: 0,
                unverified: 0,
                failed: 0,
                issues: 1,
            },
            issues: vec![CheckIssueView {
                target: CheckTargetView {
                    kind: TargetKind::Version,
                    name: None,
                    classifier: None,
                },
                path: None,
                kind: IssueKind::Version,
                message: captured.message,
                causes: captured.causes,
            }],
            unverified: Vec::new(),
        }
    }

    /// Streams one version report to Console (`Interactive` or `Plain`), inserting a blank
    /// separator line before non-first versions.
    pub(crate) fn write_console(
        &self,
        out: &mut impl Write,
        mode: ConsoleMode,
        first: bool,
    ) -> io::Result<()> {
        if !first {
            writeln!(out)?;
        }
        match mode {
            ConsoleMode::Interactive => write_version_interactive(out, self),
            ConsoleMode::Plain => write_version_plain(out, self),
        }
    }
}

/// Stable JSON wire specifications for `mcpmc check --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level array element for `mcpmc check --json`.
        pub(crate) struct Version {
            version: String,
            state: #[serde(rename_all = "snake_case")] enum {
                Intact,
                Unverified,
                Failed,
            },
            intact: bool,
            options: {
                libraries: CheckMode,
                assets: CheckMode,
                asset_index: CheckMode,
                version_jar: CheckMode,
                logging: CheckMode,
            },
            summary: {
                files: usize,
                verified: usize,
                unverified: usize,
                failed: usize,
                issues: usize,
            },
            issues: [Issue {
                target: Target,
                path: Option<String>,
                kind: #[serde(rename_all = "snake_case")] enum {
                    Path,
                    Version,
                    RootMismatch,
                    Io,
                    MissingFile,
                    NotAFile,
                    SizeMismatch,
                    HashMismatch,
                    InvalidChecksum,
                    Library,
                    Assets,
                    MissingMetadata,
                },
                message: String,
                causes: [String],
            }],
            unverified: [UnverifiedFile {
                target: Target,
                path: String,
                mode: CheckMode,
                reason: String,
            }],
        }

        /// Category verification policy reused across `options` and `unverified[].mode`.
        #[derive(Clone, Copy)]
        #[serde(rename_all = "snake_case")]
        pub(crate) enum CheckMode {
            Size,
            Hash,
            Skip,
        }

        /// Structured target descriptor reused across `issues[].target` and `unverified[].target`.
        pub(crate) struct Target {
            kind: #[serde(rename_all = "snake_case")] enum {
                Version,
                VersionJar,
                Logging,
                Library,
                AssetIndex,
                AssetObject,
            },
            name: Option<String>,
            classifier: Option<String>,
        }
    }

    impl JsonOutput for Version {}
}

impl ToJson for VersionReport {
    type Spec = json::Version;

    fn to_json(&self) -> Self::Spec {
        use json::version::{Issue, Options, State, Summary, UnverifiedFile, issue::Kind};

        json::Version {
            version: self.version.clone(),
            state: match self.state {
                CheckState::Intact => State::Intact,
                CheckState::Unverified => State::Unverified,
                CheckState::Failed => State::Failed,
            },
            intact: self.intact,
            options: Options {
                libraries: mode_to_json(self.options.libraries),
                assets: mode_to_json(self.options.assets),
                asset_index: mode_to_json(self.options.asset_index),
                version_jar: mode_to_json(self.options.version_jar),
                logging: mode_to_json(self.options.logging),
            },
            summary: Summary {
                files: self.summary.files,
                verified: self.summary.verified,
                unverified: self.summary.unverified,
                failed: self.summary.failed,
                issues: self.summary.issues,
            },
            issues: self
                .issues
                .iter()
                .map(|issue| Issue {
                    target: target_to_json(&issue.target),
                    path: issue.path.clone(),
                    kind: match issue.kind {
                        IssueKind::Path => Kind::Path,
                        IssueKind::Version => Kind::Version,
                        IssueKind::RootMismatch => Kind::RootMismatch,
                        IssueKind::Io => Kind::Io,
                        IssueKind::MissingFile => Kind::MissingFile,
                        IssueKind::NotAFile => Kind::NotAFile,
                        IssueKind::SizeMismatch => Kind::SizeMismatch,
                        IssueKind::HashMismatch => Kind::HashMismatch,
                        IssueKind::InvalidChecksum => Kind::InvalidChecksum,
                        IssueKind::Library => Kind::Library,
                        IssueKind::Assets => Kind::Assets,
                        IssueKind::MissingMetadata => Kind::MissingMetadata,
                    },
                    message: issue.message.clone(),
                    causes: issue.causes.clone(),
                })
                .collect(),
            unverified: self
                .unverified
                .iter()
                .map(|file| UnverifiedFile {
                    target: target_to_json(&file.target),
                    path: file.path.clone(),
                    mode: mode_to_json(file.mode),
                    reason: file.reason.to_owned(),
                })
                .collect(),
        }
    }
}

impl ToJson for [VersionReport] {
    type Spec = Vec<json::Version>;

    fn to_json(&self) -> Self::Spec {
        self.iter().map(ToJson::to_json).collect()
    }
}

impl ToConsole for VersionReport {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        self.write_console(out, mode, true)
    }
}

impl ToConsole for [VersionReport] {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        for (index, report) in self.iter().enumerate() {
            report.write_console(out, mode, index == 0)?;
        }
        Ok(())
    }
}

/// Writes the top-level JSON array of checked versions via the single JSON gateway.
pub(crate) fn write_json(out: &mut impl Write, reports: &[VersionReport]) -> io::Result<()> {
    gateway::write_value(out, reports)
}

fn mode_to_json(mode: CheckMode) -> json::CheckMode {
    match mode {
        CheckMode::Size => json::CheckMode::Size,
        CheckMode::Hash => json::CheckMode::Hash,
        CheckMode::Skip => json::CheckMode::Skip,
    }
}

fn target_to_json(target: &CheckTargetView) -> json::Target {
    use json::target::Kind;

    json::Target {
        kind: match target.kind {
            TargetKind::Version => Kind::Version,
            TargetKind::VersionJar => Kind::VersionJar,
            TargetKind::Logging => Kind::Logging,
            TargetKind::Library => Kind::Library,
            TargetKind::AssetIndex => Kind::AssetIndex,
            TargetKind::AssetObject => Kind::AssetObject,
        },
        name: target.name.clone(),
        classifier: target.classifier.clone(),
    }
}

fn write_version_interactive(out: &mut impl Write, report: &VersionReport) -> io::Result<()> {
    let style = OutputStyle::new();
    let badge = format!("[{}]", report.state.as_str());
    let badge = match report.state {
        CheckState::Intact => style.success(badge),
        CheckState::Failed => style.danger(badge),
        CheckState::Unverified => style.warning(badge),
    };
    let mut writer = ConsoleWriter::new(out);
    writeln!(writer, "{} {badge}", style.primary(text(&report.version)))?;
    let mut body = writer.subwriter();
    writeln!(
        body,
        "{}",
        style.muted(format!(
            "options: libraries={}, assets={}, asset_index={}, version_jar={}, logging={}",
            report.options.libraries.as_str(),
            report.options.assets.as_str(),
            report.options.asset_index.as_str(),
            report.options.version_jar.as_str(),
            report.options.logging.as_str(),
        ))
    )?;
    writeln!(
        body,
        "{}",
        style.muted(format!(
            "summary: files={}, verified={}, unverified={}, failed={}, issues={}",
            report.summary.files,
            report.summary.verified,
            report.summary.unverified,
            report.summary.failed,
            report.summary.issues,
        ))
    )?;
    for issue in &report.issues {
        writeln!(
            body,
            "{} {}",
            style.danger("[failed]"),
            style.important(text(&issue.target.label()))
        )?;
        let mut detail = body.subwriter();
        if let Some(path) = &issue.path {
            writeln!(detail, "{} {}", style.muted("path:"), style.muted(text(path)))?;
        }
        writeln!(detail, "{} {}", style.danger("error:"), text(&issue.message))?;
        for cause in &issue.causes {
            writeln!(detail, "{} {}", style.muted("caused by:"), text(cause))?;
        }
    }
    for file in &report.unverified {
        writeln!(
            body,
            "{} {}",
            style.warning("[unverified]"),
            style.important(text(&file.target.label()))
        )?;
        let mut detail = body.subwriter();
        writeln!(
            detail,
            "{} {}",
            style.muted("path:"),
            style.muted(text(&file.path))
        )?;
        writeln!(
            detail,
            "{} {} (mode={})",
            style.warning("reason:"),
            file.reason,
            file.mode.as_str()
        )?;
    }
    Ok(())
}

fn write_version_plain(out: &mut impl Write, report: &VersionReport) -> io::Result<()> {
    writeln!(out, "version: {}", text(&report.version))?;
    writeln!(out, "state: {}", report.state.as_str())?;
    writeln!(
        out,
        "options: libraries={} assets={} asset_index={} version_jar={} logging={}",
        report.options.libraries.as_str(),
        report.options.assets.as_str(),
        report.options.asset_index.as_str(),
        report.options.version_jar.as_str(),
        report.options.logging.as_str(),
    )?;
    writeln!(
        out,
        "summary: files={} verified={} unverified={} failed={} issues={}",
        report.summary.files,
        report.summary.verified,
        report.summary.unverified,
        report.summary.failed,
        report.summary.issues,
    )?;
    if !report.issues.is_empty() {
        writeln!(out, "issues:")?;
        for issue in &report.issues {
            writeln!(
                out,
                "  - [{}] {}",
                issue.kind.as_str(),
                text(&issue.target.label())
            )?;
            if let Some(path) = &issue.path {
                writeln!(out, "    path: {}", text(path))?;
            }
            writeln!(out, "    message: {}", text(&issue.message))?;
            for cause in &issue.causes {
                writeln!(out, "    caused by: {}", text(cause))?;
            }
        }
    }
    if !report.unverified.is_empty() {
        writeln!(out, "unverified:")?;
        for file in &report.unverified {
            writeln!(
                out,
                "  - [{}] {}",
                file.mode.as_str(),
                text(&file.target.label())
            )?;
            writeln!(out, "    path: {}", text(&file.path))?;
            writeln!(out, "    reason: {}", file.reason)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_reports() -> Vec<VersionReport> {
        vec![
            VersionReport {
                version: "1.21.1".to_owned(),
                state: CheckState::Intact,
                intact: true,
                options: CheckOptionsView::from_backend(CheckOptions::default()),
                summary: CheckSummary {
                    files: 120,
                    verified: 120,
                    unverified: 0,
                    failed: 0,
                    issues: 0,
                },
                issues: Vec::new(),
                unverified: Vec::new(),
            },
            VersionReport {
                version: "corrupt-pack".to_owned(),
                state: CheckState::Failed,
                intact: false,
                options: CheckOptionsView::from_backend(CheckOptions::default()),
                summary: CheckSummary {
                    files: 120,
                    verified: 118,
                    unverified: 1,
                    failed: 1,
                    issues: 1,
                },
                issues: vec![CheckIssueView {
                    target: CheckTargetView {
                        kind: TargetKind::Library,
                        name: Some("com.example:demo:1.0".to_owned()),
                        classifier: None,
                    },
                    path: Some(
                        "/very/long/root/.minecraft/libraries/com/example/demo/1.0/demo-1.0.jar"
                            .to_owned(),
                    ),
                    kind: IssueKind::HashMismatch,
                    message: "SHA-1 mismatch: expected one of [\"0123\"], found \"fedc\""
                        .to_owned(),
                    causes: vec!["digest mismatch".to_owned()],
                }],
                unverified: vec![UnverifiedFileView {
                    target: CheckTargetView {
                        kind: TargetKind::VersionJar,
                        name: None,
                        classifier: None,
                    },
                    path: "/very/long/root/.minecraft/versions/corrupt-pack/corrupt-pack.jar"
                        .to_owned(),
                    mode: CheckMode::Hash,
                    reason: "no SHA-1 metadata",
                }],
            },
        ]
    }

    #[test]
    fn json_array_embeds_structured_options_summary_issues_and_unverified() {
        let reports = sample_reports();
        let mut buf = Vec::new();
        write_json(&mut buf, &reports).unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&buf).unwrap();
        let arr = parsed.as_array().unwrap();
        assert_eq!(arr.len(), 2);

        assert_eq!(arr[0]["version"], "1.21.1");
        assert_eq!(arr[0]["state"], "intact");
        assert_eq!(arr[0]["intact"], true);
        assert_eq!(arr[0]["options"]["assets"], "size");
        assert_eq!(arr[0]["options"]["libraries"], "hash");
        assert_eq!(arr[0]["summary"]["files"], 120);
        assert_eq!(arr[0]["issues"], serde_json::json!([]));
        assert_eq!(arr[0]["unverified"], serde_json::json!([]));

        let issue = &arr[1]["issues"][0];
        assert_eq!(issue["target"]["kind"], "library");
        assert_eq!(issue["target"]["name"], "com.example:demo:1.0");
        assert!(issue["target"]["classifier"].is_null());
        assert_eq!(issue["kind"], "hash_mismatch");
        assert_eq!(issue["causes"], serde_json::json!(["digest mismatch"]));

        let unv = &arr[1]["unverified"][0];
        assert_eq!(unv["target"]["kind"], "version_jar");
        assert!(unv["target"]["name"].is_null());
        assert!(unv["target"]["classifier"].is_null());
        assert_eq!(unv["mode"], "hash");
        assert_eq!(unv["reason"], "no SHA-1 metadata");
    }

    #[test]
    fn plain_console_renders_unwrapped_structured_blocks_and_omits_empty_sections() {
        let reports = sample_reports();
        let mut buf = Vec::new();
        reports.as_slice().to_console(&mut buf, ConsoleMode::Plain).unwrap();
        let rendered = String::from_utf8(buf).unwrap();
        assert!(!rendered.contains("\x1b["));

        let blocks: Vec<_> = rendered.split("\n\n").collect();
        assert_eq!(blocks.len(), 2);
        assert!(blocks[0].contains("version: 1.21.1\nstate: intact\n"));
        assert!(
            blocks[0].contains(
                "options: libraries=hash assets=size asset_index=hash version_jar=hash logging=hash\n"
            )
        );
        assert!(
            blocks[0].contains("summary: files=120 verified=120 unverified=0 failed=0 issues=0")
        );
        assert!(!blocks[0].contains("issues:"));
        assert!(!blocks[0].contains("unverified:"));

        assert!(blocks[1].contains("issues:\n  - [hash_mismatch] library com.example:demo:1.0\n"));
        assert!(blocks[1].contains(
            "    path: /very/long/root/.minecraft/libraries/com/example/demo/1.0/demo-1.0.jar\n"
        ));
        assert!(blocks[1].contains("    caused by: digest mismatch\n"));
        assert!(blocks[1].contains("unverified:\n  - [hash] version JAR\n"));
        assert!(blocks[1].contains("    reason: no SHA-1 metadata\n"));
    }

    #[test]
    fn target_views_map_all_six_backend_variants() {
        let cases = [
            (CheckTarget::Version, TargetKind::Version, "version"),
            (CheckTarget::VersionJar, TargetKind::VersionJar, "version JAR"),
            (
                CheckTarget::Logging {
                    id: "client-1.12.xml".into(),
                },
                TargetKind::Logging,
                "logging config client-1.12.xml",
            ),
            (
                CheckTarget::Library {
                    name: "org.lwjgl:lwjgl:3.3.3".into(),
                    classifier: Some("natives-macos".into()),
                },
                TargetKind::Library,
                "library org.lwjgl:lwjgl:3.3.3 (natives-macos)",
            ),
            (
                CheckTarget::AssetIndex { id: "17".into() },
                TargetKind::AssetIndex,
                "asset index 17",
            ),
            (
                CheckTarget::AssetObject {
                    name: "icons/icon.png".into(),
                },
                TargetKind::AssetObject,
                "asset icons/icon.png",
            ),
        ];
        for (backend, expected_kind, expected_label) in cases {
            let view = CheckTargetView::from_backend(&backend);
            assert_eq!(view.kind, expected_kind);
            assert_eq!(view.label(), expected_label);
        }
    }
}
