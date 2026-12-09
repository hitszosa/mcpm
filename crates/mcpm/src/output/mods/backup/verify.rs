//! Output contract (`Console`, `TSV`, and `JSON`) for `mcpm-tools mods backup verify`.

use std::{
    borrow::Cow,
    io::{self, Write},
    path::Path,
};

use clap::ValueEnum;
use kacco::operations::mods::backup::VerifiedBackup;

use super::shared::{
    self, error_summary_cell, file_record_to_json, write_manifest_details,
};
use crate::{
    display::{console::ConsoleWriter, size::size, style::text},
    output::{
        ConsoleMode, ModeSpec, ToConsole, ToJson, ToTsv, TsvColumn,
        shared::error,
        tsv::{write_columns_header, write_columns_row},
    },
};

/// Supported output modes for `mods backup verify` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Selectable TSV columns for `mods backup verify` (5 defaults / 7 total).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum VerifyColumn {
    Backup,
    Status,
    Files,
    Size,
    Checksum,
    #[value(alias = "manifest-size")]
    ManifestSize,
    Error,
}

impl VerifyColumn {
    /// Default 5 TSV columns emitted when neither `--columns` nor `--column` is passed.
    pub(crate) const DEFAULTS: &'static [Self] = &[
        Self::Backup,
        Self::Status,
        Self::Files,
        Self::Size,
        Self::Checksum,
    ];
}

impl TsvColumn for VerifyColumn {
    const ALL: &'static [Self] = &[
        Self::Backup,
        Self::Status,
        Self::Files,
        Self::Size,
        Self::Checksum,
        Self::ManifestSize,
        Self::Error,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Backup => "backup",
            Self::Status => "status",
            Self::Files => "files",
            Self::Size => "size",
            Self::Checksum => "checksum",
            Self::ManifestSize => "manifest_size",
            Self::Error => "error",
        }
    }
}

/// One verified backup entry for streaming Console/TSV output or JSON array assembly.
pub(crate) struct Entry<'a> {
    pub(crate) path: &'a Path,
    pub(crate) verified: Option<&'a VerifiedBackup>,
    pub(crate) error: Option<&'a anyhow::Error>,
    pub(crate) error_json: Option<error::json::Error>,
}

impl Entry<'_> {
    fn total_size(&self) -> Option<u128> {
        self.verified.map(|verified| {
            u128::from(verified.manifest_size())
                + verified
                    .manifest()
                    .files()
                    .iter()
                    .map(|file| u128::from(file.size()))
                    .sum::<u128>()
        })
    }

    fn directory(&self) -> &Path {
        self.verified
            .map(VerifiedBackup::directory)
            .unwrap_or(self.path)
    }

    /// Streams one backup block in Console mode.
    pub(crate) fn write_console(
        &self,
        out: &mut impl Write,
        mode: ConsoleMode,
        details: bool,
        first: bool,
    ) -> io::Result<()> {
        let style = mode.style();
        let status = if self.verified.is_some() {
            "valid"
        } else {
            "invalid"
        };
        let directory = self.directory();
        let total = self.total_size();
        {
            let mut console = ConsoleWriter::new(out);
            if mode == ConsoleMode::Interactive || !first {
                writeln!(console)?;
            }
            writeln!(
                console,
                "Backup: {}",
                style.primary(text(&directory.to_string_lossy()))
            )?;
            let mut fields = console.subwriter();
            let state = if self.verified.is_some() {
                style.success(status)
            } else {
                style.danger(status)
            };
            writeln!(fields, "Status: {state}")?;
            if let Some(verified) = self.verified {
                writeln!(fields, "Files: {}", verified.manifest().files().len())?;
                writeln!(fields, "Size: {}", size(total.unwrap(), &style))?;
                writeln!(
                    fields,
                    "Checksum: {}",
                    style.muted(verified.manifest().checksum())
                )?;
            }
        }
        if details && let Some(verified) = self.verified {
            write_manifest_details(out, verified.manifest(), mode)?;
        }
        Ok(())
    }

    /// Streams one escaped TSV row for this backup.
    pub(crate) fn write_tsv_row(
        &self,
        out: &mut impl Write,
        columns: &[VerifyColumn],
    ) -> io::Result<()> {
        let directory = self.directory().to_string_lossy();
        let status = if self.verified.is_some() {
            "valid"
        } else {
            "invalid"
        };
        let files = self
            .verified
            .map(|verified| verified.manifest().files().len().to_string())
            .unwrap_or_default();
        let total = self
            .total_size()
            .map(|bytes| bytes.to_string())
            .unwrap_or_default();
        let checksum = self
            .verified
            .map(|verified| verified.manifest().checksum().to_string())
            .unwrap_or_default();
        let manifest_size = self
            .verified
            .map(|verified| verified.manifest_size().to_string())
            .unwrap_or_default();
        let error_cell = error_summary_cell(self.error);
        write_columns_row(out, columns, |col| match col {
            VerifyColumn::Backup => Cow::Borrowed(directory.as_ref()),
            VerifyColumn::Status => Cow::Borrowed(status),
            VerifyColumn::Files => Cow::Borrowed(files.as_str()),
            VerifyColumn::Size => Cow::Borrowed(total.as_str()),
            VerifyColumn::Checksum => Cow::Borrowed(checksum.as_str()),
            VerifyColumn::ManifestSize => Cow::Borrowed(manifest_size.as_str()),
            VerifyColumn::Error => Cow::Borrowed(error_cell.as_ref()),
        })
    }

    /// Projects this entry into its stable JSON array element.
    pub(crate) fn to_json_item(&self) -> json::Item {
        use json::item::Status;

        let backup = self.directory().to_string_lossy().into_owned();
        match self.verified {
            Some(verified) => json::Item {
                backup,
                status: Status::Valid,
                file_count: Some(verified.manifest().files().len()),
                manifest_size: Some(verified.manifest_size()),
                size: self.total_size(),
                checksum: Some(verified.manifest().checksum().to_string()),
                files: Some(
                    verified
                        .manifest()
                        .files()
                        .iter()
                        .map(file_record_to_json)
                        .collect(),
                ),
                error: None,
            },
            None => json::Item {
                backup,
                status: Status::Invalid,
                file_count: None,
                manifest_size: None,
                size: None,
                checksum: None,
                files: None,
                error: self.error_json.clone(),
            },
        }
    }
}

/// Unified batch output model for `mods backup verify` (`Console`, `TSV`, and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) items: &'a [Entry<'a>],
    pub(crate) details: bool,
}

/// Stable JSON wire specification for `mods backup verify --json`.
pub(crate) mod json {
    use super::shared;
    use crate::output::{json::JsonOutput, shared::error};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Per-backup JSON array element for `mcpm-tools mods backup verify --json`.
        pub(crate) struct Item {
            backup: String,
            status: #[serde(rename_all = "snake_case")] enum {
                Valid,
                Invalid,
            },
            file_count: Option<usize>,
            manifest_size: Option<u64>,
            size: Option<u128>,
            checksum: Option<String>,
            files: Option<[shared::json::FileRecord]>,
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
    type Column = VerifyColumn;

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
