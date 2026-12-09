//! Unified output contract for `mcpm-tools cache verify` (`Console`, `TSV`, and `JSON`).

use std::io::{self, Write};

use clap::ValueEnum;
use kacco::operations::cache::{ContentStatus, VerificationItem, VerificationSummary};
use kacco_exec::error::PortableError;

use super::shared::stderr_style_for;
use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson, ToTsv, TsvColumn, tsv},
};

/// Supported output modes for `mcpm-tools cache verify` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// 4-column TSV schema for `mcpm-tools cache verify`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum VerifyColumn {
    Blake3,
    Status,
    Reason,
    Removal,
}

impl VerifyColumn {
    /// Default 3 columns emitted when no explicit column flags are provided.
    pub(crate) const DEFAULTS: &'static [Self] = &[Self::Blake3, Self::Status, Self::Reason];
}

impl TsvColumn for VerifyColumn {
    const ALL: &'static [Self] = &[Self::Blake3, Self::Status, Self::Reason, Self::Removal];

    fn name(self) -> &'static str {
        match self {
            Self::Blake3 => "blake3",
            Self::Status => "status",
            Self::Reason => "reason",
            Self::Removal => "removal",
        }
    }
}

/// Formats an item's error chain as a single-line reason summary (`""` when absent).
pub(crate) fn reason_summary(error: Option<&PortableError>) -> String {
    error
        .map(|err| format!("{:#}", err.as_inner()))
        .unwrap_or_default()
}

/// Canonical status label for an item's `--autoremove` result (`""` when not attempted).
pub(crate) fn removal_status_str(removal: Option<&Result<bool, PortableError>>) -> &'static str {
    match removal {
        None => "",
        Some(Ok(true)) => "removed",
        Some(Ok(false)) => "absent",
        Some(Err(_)) => "failed",
    }
}

/// Single streamed verification item rendered in `Console` or `TSV` mode.
pub(crate) struct ItemRow<'a> {
    pub(crate) item: &'a VerificationItem,
}

/// Verification summary statistics rendered to `stdout` (`Console`) or `stderr` (`TSV`).
pub(crate) struct Summary<'a> {
    pub(crate) summary: &'a VerificationSummary,
}

/// Complete verification report model for `JSON` (and batch rendering).
pub(crate) struct Output<'a> {
    pub(crate) structure_only: bool,
    pub(crate) autoremove: bool,
    pub(crate) summary: &'a VerificationSummary,
    pub(crate) entries: &'a [VerificationItem],
}

/// Stable JSON wire specifications for `mcpm-tools cache verify --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm-tools cache verify --json`.
        pub(crate) struct VerifyReport {
            ok: bool,
            structure_only: bool,
            autoremove: bool,
            summary: {
                checked: usize,
                available: usize,
                failed: usize,
                removal: Option<{
                    removed: usize,
                    absent: usize,
                    failed: usize,
                }>,
            },
            entries: [VerifyEntry {
                blake3: String,
                status: String,
                error: Option<String>,
                removal: Option<{
                    status: String,
                    error: Option<String>,
                }>,
            }],
        }
    }

    impl JsonOutput for VerifyReport {}
}

impl ToJson for Output<'_> {
    type Spec = json::VerifyReport;

    fn to_json(&self) -> Self::Spec {
        use json::verify_report::{
            Summary as SummaryJson, VerifyEntry, summary::Removal as RemovalSummaryJson,
            verify_entry::Removal as EntryRemovalJson,
        };

        let entries = self
            .entries
            .iter()
            .map(|item| {
                let error = item.error.as_ref().map(|e| format!("{:#}", e.as_inner()));
                let removal = item.removal.as_ref().map(|result| match result {
                    Ok(true) => EntryRemovalJson {
                        status: "removed".to_owned(),
                        error: None,
                    },
                    Ok(false) => EntryRemovalJson {
                        status: "absent".to_owned(),
                        error: None,
                    },
                    Err(err) => EntryRemovalJson {
                        status: "failed".to_owned(),
                        error: Some(format!("{:#}", err.as_inner())),
                    },
                });
                VerifyEntry {
                    blake3: item.id.to_string(),
                    status: item.status.stable_label().to_owned(),
                    error,
                    removal,
                }
            })
            .collect();

        json::VerifyReport {
            ok: self.summary.failed == 0,
            structure_only: self.structure_only,
            autoremove: self.autoremove,
            summary: SummaryJson {
                checked: self.summary.available + self.summary.failed,
                available: self.summary.available,
                failed: self.summary.failed,
                removal: self.summary.removal.as_ref().map(|r| RemovalSummaryJson {
                    removed: r.removed,
                    absent: r.absent,
                    failed: r.failed,
                }),
            },
            entries,
        }
    }
}

impl ToConsole for ItemRow<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut out = ConsoleWriter::new(out);
        let status_label = self.item.status.stable_label();
        let status = if self.item.status == ContentStatus::Available {
            style.success(status_label)
        } else {
            style.warning(status_label)
        };
        let reason = reason_summary(self.item.error.as_ref());
        let reason_suffix = if reason.is_empty() {
            String::new()
        } else {
            format!(" ({})", text(&reason))
        };
        let removal = removal_status_str(self.item.removal.as_ref());
        let removal_suffix = match removal {
            "" => String::new(),
            "removed" => format!(" [{}]", style.success(removal)),
            "absent" => format!(" [{}]", style.muted(removal)),
            "failed" => format!(" [{}]", style.danger(removal)),
            other => format!(" [{other}]"),
        };
        writeln!(
            out,
            "{}  {status}{reason_suffix}{removal_suffix}",
            style.primary(self.item.id)
        )
    }
}

impl ToTsv for ItemRow<'_> {
    type Column = VerifyColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        tsv::write_columns_header(out, headers, columns)?;
        write_item_tsv_row(out, self.item, columns)
    }
}

impl Summary<'_> {
    /// Renders verification statistics to `stderr` (for `TSV` mode so `stdout` stays pure TSV).
    pub(crate) fn write_stderr(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        write_summary_with_style(out, self.summary, &stderr_style_for(mode))
    }
}

impl ToConsole for Summary<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        write_summary_with_style(out, self.summary, &mode.style())
    }
}

fn write_summary_with_style(
    out: &mut impl Write,
    summary: &VerificationSummary,
    style: &OutputStyle,
) -> io::Result<()> {
    let mut out = ConsoleWriter::new(out);
    let checked = summary.available + summary.failed;
    let available = style.success(summary.available);
    let failed = if summary.failed == 0 {
        summary.failed.to_string()
    } else {
        style.danger(summary.failed)
    };
    writeln!(
        out,
        "Verification: {checked} checked, {available} available, {failed} failed"
    )?;
    if let Some(removal) = &summary.removal {
        let removed = style.success(removal.removed);
        let failed = if removal.failed == 0 {
            removal.failed.to_string()
        } else {
            style.danger(removal.failed)
        };
        writeln!(
            out,
            "Autoremove: {removed} removed, {} already absent, {failed} failed",
            removal.absent
        )?;
    }
    Ok(())
}

pub(crate) fn write_tsv_header(
    out: &mut impl Write,
    headers: bool,
    columns: &[VerifyColumn],
) -> io::Result<()> {
    tsv::write_columns_header(out, headers, columns)
}

pub(crate) fn write_item_tsv_row(
    out: &mut impl Write,
    item: &VerificationItem,
    columns: &[VerifyColumn],
) -> io::Result<()> {
    let blake3 = item.id.to_string();
    let status = item.status.stable_label();
    let reason = reason_summary(item.error.as_ref());
    let removal = removal_status_str(item.removal.as_ref());
    tsv::write_columns_row(out, columns, |column| match column {
        VerifyColumn::Blake3 => blake3.as_str(),
        VerifyColumn::Status => status,
        VerifyColumn::Reason => reason.as_str(),
        VerifyColumn::Removal => removal,
    })
}
