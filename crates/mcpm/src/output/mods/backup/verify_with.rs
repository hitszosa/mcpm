//! Output contract (`Console`, `TSV`, and `JSON`) for `mcpm-tools mods backup verify-with`.

use std::{
    borrow::Cow,
    io::{self, Write},
    path::Path,
};

use clap::ValueEnum;
use kacco::operations::mods::backup::{Comparison, DirectoryChecksum, FileDifference, Target};

use super::shared::{
    self, error_summary_cell, file_record_to_json, write_manifest_details,
};
use crate::{
    display::{
        console::ConsoleWriter,
        size::size,
        style::{OutputStyle, text},
    },
    output::{
        ConsoleMode, ModeSpec, ToConsole, ToJson, ToTsv, TsvColumn,
        shared::error,
        tsv::{write_columns_header, write_columns_row},
    },
};

/// Supported output modes for `mods backup verify-with` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Selectable TSV columns for `mods backup verify-with` (6 defaults / 10 total).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum VerifyWithColumn {
    #[value(alias = "target-type")]
    TargetType,
    Target,
    Directory,
    Status,
    #[value(alias = "expected-checksum")]
    ExpectedChecksum,
    #[value(alias = "actual-checksum")]
    ActualChecksum,
    Missing,
    Unexpected,
    Changed,
    Error,
}

impl VerifyWithColumn {
    /// Default 6 TSV columns emitted when neither `--columns` nor `--column` is passed.
    pub(crate) const DEFAULTS: &'static [Self] = &[
        Self::TargetType,
        Self::Target,
        Self::Directory,
        Self::Status,
        Self::ExpectedChecksum,
        Self::ActualChecksum,
    ];
}

impl TsvColumn for VerifyWithColumn {
    const ALL: &'static [Self] = &[
        Self::TargetType,
        Self::Target,
        Self::Directory,
        Self::Status,
        Self::ExpectedChecksum,
        Self::ActualChecksum,
        Self::Missing,
        Self::Unexpected,
        Self::Changed,
        Self::Error,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::TargetType => "target_type",
            Self::Target => "target",
            Self::Directory => "directory",
            Self::Status => "status",
            Self::ExpectedChecksum => "expected_checksum",
            Self::ActualChecksum => "actual_checksum",
            Self::Missing => "missing",
            Self::Unexpected => "unexpected",
            Self::Changed => "changed",
            Self::Error => "error",
        }
    }
}

/// One target comparison entry for streaming Console/TSV output or JSON array assembly.
pub(crate) struct Entry<'a> {
    pub(crate) target: &'a Target,
    pub(crate) directory: &'a Path,
    pub(crate) computed: Option<&'a DirectoryChecksum>,
    pub(crate) comparison: Option<&'a Comparison>,
    pub(crate) error: Option<&'a anyhow::Error>,
    pub(crate) error_json: Option<error::json::Error>,
}

impl Entry<'_> {
    fn resolved_directory(&self) -> &Path {
        self.computed
            .map(DirectoryChecksum::directory)
            .unwrap_or(self.directory)
    }

    fn status_label(&self) -> &'static str {
        match self.comparison {
            Some(comparison) if comparison.matches() => "match",
            Some(_) => "mismatch",
            None => "failed",
        }
    }

    fn diff_counts(&self) -> Option<(usize, usize, usize)> {
        if !matches!(self.target, Target::Backup(_)) {
            return None;
        }
        let comparison = self.comparison?;
        let (mut missing, mut unexpected, mut changed) = (0, 0, 0);
        for diff in comparison.differences() {
            match diff {
                FileDifference::Missing { .. } => missing += 1,
                FileDifference::Unexpected { .. } => unexpected += 1,
                FileDifference::Changed { .. } => changed += 1,
            }
        }
        Some((missing, unexpected, changed))
    }

    /// Streams one target comparison block in Console mode.
    pub(crate) fn write_console(
        &self,
        out: &mut impl Write,
        mode: ConsoleMode,
        details: bool,
        first: bool,
    ) -> io::Result<()> {
        let style = mode.style();
        let directory = self.resolved_directory();
        let status = self.status_label();
        let kind = self.target.kind();
        let target_value = self.target.value();
        {
            let mut console = ConsoleWriter::new(out);
            if mode == ConsoleMode::Interactive || !first {
                writeln!(console)?;
            }
            writeln!(
                console,
                "Target ({kind}): {}",
                style.secondary(text(&target_value))
            )?;
            let mut fields = console.subwriter();
            writeln!(
                fields,
                "Directory: {}",
                style.muted(text(&directory.to_string_lossy()))
            )?;
            let state = if self.comparison.is_some_and(Comparison::matches) {
                style.success(status)
            } else {
                style.danger(status)
            };
            writeln!(fields, "Status: {state}")?;
            if let Some(comparison) = self.comparison {
                writeln!(
                    fields,
                    "Expected checksum: {}",
                    style.muted(comparison.expected())
                )?;
                writeln!(
                    fields,
                    "Actual checksum: {}",
                    style.primary(comparison.actual())
                )?;
                for difference in comparison.differences() {
                    write_file_difference(&mut fields, difference, &style)?;
                }
            } else if let Some(computed) = self.computed {
                writeln!(
                    fields,
                    "Actual checksum: {}",
                    style.primary(computed.manifest().checksum())
                )?;
            }
        }
        if details && let Some(computed) = self.computed {
            write_manifest_details(out, computed.manifest(), mode)?;
        }
        Ok(())
    }

    /// Streams one escaped TSV row for this target comparison.
    pub(crate) fn write_tsv_row(
        &self,
        out: &mut impl Write,
        columns: &[VerifyWithColumn],
    ) -> io::Result<()> {
        let target_type = self.target.kind();
        let target = self.target.value();
        let directory = self.resolved_directory().to_string_lossy();
        let status = self.status_label();
        let expected = self
            .comparison
            .map(|comparison| comparison.expected().to_string())
            .unwrap_or_default();
        let actual = self
            .comparison
            .map(|comparison| comparison.actual().to_string())
            .or_else(|| {
                self.computed
                    .map(|computed| computed.manifest().checksum().to_string())
            })
            .unwrap_or_default();
        let (missing, unexpected, changed) = match self.diff_counts() {
            Some((m, u, c)) => (m.to_string(), u.to_string(), c.to_string()),
            None => (String::new(), String::new(), String::new()),
        };
        let error_cell = error_summary_cell(self.error);
        write_columns_row(out, columns, |col| match col {
            VerifyWithColumn::TargetType => Cow::Borrowed(target_type),
            VerifyWithColumn::Target => Cow::Borrowed(target.as_str()),
            VerifyWithColumn::Directory => Cow::Borrowed(directory.as_ref()),
            VerifyWithColumn::Status => Cow::Borrowed(status),
            VerifyWithColumn::ExpectedChecksum => Cow::Borrowed(expected.as_str()),
            VerifyWithColumn::ActualChecksum => Cow::Borrowed(actual.as_str()),
            VerifyWithColumn::Missing => Cow::Borrowed(missing.as_str()),
            VerifyWithColumn::Unexpected => Cow::Borrowed(unexpected.as_str()),
            VerifyWithColumn::Changed => Cow::Borrowed(changed.as_str()),
            VerifyWithColumn::Error => Cow::Borrowed(error_cell.as_ref()),
        })
    }

    /// Projects this entry into its stable JSON array element.
    pub(crate) fn to_json_item(&self) -> json::Item {
        use json::item::{Status, TargetType};

        let target_type = match self.target {
            Target::Backup(_) => TargetType::Backup,
            Target::Checksum(_) => TargetType::Checksum,
        };
        let status = match self.comparison {
            Some(comparison) if comparison.matches() => Status::Match,
            Some(_) => Status::Mismatch,
            None => Status::Failed,
        };
        let differences = if matches!(self.target, Target::Backup(_)) {
            self.comparison.map(|comparison| {
                comparison
                    .differences()
                    .iter()
                    .map(difference_to_json)
                    .collect()
            })
        } else {
            None
        };
        json::Item {
            target_type,
            target: self.target.value(),
            directory: self.resolved_directory().to_string_lossy().into_owned(),
            status,
            expected_checksum: self
                .comparison
                .map(|comparison| comparison.expected().to_string()),
            actual_checksum: self
                .comparison
                .map(|comparison| comparison.actual().to_string())
                .or_else(|| {
                    self.computed
                        .map(|computed| computed.manifest().checksum().to_string())
                }),
            differences,
            error: self.error_json.clone(),
        }
    }
}

/// Unified batch output model for `mods backup verify-with` (`Console`, `TSV`, and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) items: &'a [Entry<'a>],
    pub(crate) details: bool,
}

/// Stable JSON wire specification for `mods backup verify-with --json`.
pub(crate) mod json {
    use super::shared;
    use crate::output::{json::JsonOutput, shared::error};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Per-target JSON array element for `mcpm-tools mods backup verify-with --json`.
        pub(crate) struct Item {
            target_type: #[serde(rename_all = "snake_case")] enum {
                Backup,
                Checksum,
            },
            target: String,
            directory: String,
            status: #[serde(rename_all = "snake_case")] enum {
                Match,
                Mismatch,
                Failed,
            },
            expected_checksum: Option<String>,
            actual_checksum: Option<String>,
            differences: Option<[{
                kind: #[serde(rename_all = "snake_case")] enum {
                    Missing,
                    Unexpected,
                    Changed,
                },
                path: String,
                expected: Option<shared::json::FileRecord>,
                actual: Option<shared::json::FileRecord>,
            }]>,
            error: Option<error::json::Error>,
        }
    }

    impl JsonOutput for Item {}
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::Item>;

    fn to_json(&self) -> Self::Spec {
        self.items.iter().map(Entry::to_json_item).collect()
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        for (index, item) in self.items.iter().enumerate() {
            item.write_console(out, mode, self.details, index == 0)?;
        }
        Ok(())
    }
}

impl ToTsv for Output<'_> {
    type Column = VerifyWithColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        write_columns_header(out, headers, columns)?;
        for item in self.items {
            item.write_tsv_row(out, columns)?;
        }
        Ok(())
    }
}

fn difference_to_json(difference: &FileDifference) -> json::item::DifferencesItem {
    use json::item::{DifferencesItem, differences_item::Kind};

    match difference {
        FileDifference::Missing { expected } => DifferencesItem {
            kind: Kind::Missing,
            path: expected.path().to_owned(),
            expected: Some(file_record_to_json(expected)),
            actual: None,
        },
        FileDifference::Unexpected { actual } => DifferencesItem {
            kind: Kind::Unexpected,
            path: actual.path().to_owned(),
            expected: None,
            actual: Some(file_record_to_json(actual)),
        },
        FileDifference::Changed { expected, actual } => DifferencesItem {
            kind: Kind::Changed,
            path: actual.path().to_owned(),
            expected: Some(file_record_to_json(expected)),
            actual: Some(file_record_to_json(actual)),
        },
    }
}

fn write_file_difference(
    out: &mut ConsoleWriter<'_>,
    difference: &FileDifference,
    style: &OutputStyle,
) -> io::Result<()> {
    match difference {
        FileDifference::Missing { expected } => {
            writeln!(out, "Missing: {}", style.important(text(expected.path())))
        }
        FileDifference::Unexpected { actual } => {
            writeln!(out, "Unexpected: {}", style.important(text(actual.path())))
        }
        FileDifference::Changed { expected, actual } => {
            writeln!(out, "Changed: {}", style.important(text(actual.path())))?;
            let mut fields = out.subwriter();
            if expected.size() != actual.size() {
                writeln!(
                    fields,
                    "Expected size: {}",
                    size(u128::from(expected.size()), style)
                )?;
                writeln!(
                    fields,
                    "Actual size: {}",
                    size(u128::from(actual.size()), style)
                )?;
            }
            if expected.blake3() != actual.blake3() {
                writeln!(
                    fields,
                    "Expected BLAKE3: {}",
                    style.muted(expected.blake3())
                )?;
                writeln!(fields, "Actual BLAKE3: {}", style.muted(actual.blake3()))?;
            }
            Ok(())
        }
    }
}
