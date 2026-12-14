//! Output contract (`Console`, `TSV`, and `JSON`) for `mcpm-tools mods backup checksum`.

use std::{
    borrow::Cow,
    io::{self, Write},
    path::Path,
};

use clap::ValueEnum;
use kacco::operations::mods::backup::DirectoryChecksum;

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

/// Supported output modes for `mods backup checksum` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Selectable TSV columns for `mods backup checksum` (2 defaults / 6 total).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum ChecksumColumn {
    Directory,
    Checksum,
    Status,
    Files,
    Size,
    Error,
}

impl ChecksumColumn {
    /// Default 2 TSV columns emitted when neither `--columns` nor `--column` is passed.
    pub(crate) const DEFAULTS: &'static [Self] = &[Self::Directory, Self::Checksum];
}

impl TsvColumn for ChecksumColumn {
    const ALL: &'static [Self] = &[
        Self::Directory,
        Self::Checksum,
        Self::Status,
        Self::Files,
        Self::Size,
        Self::Error,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::Checksum => "checksum",
            Self::Status => "status",
            Self::Files => "files",
            Self::Size => "size",
            Self::Error => "error",
        }
    }
}

/// One computed directory checksum entry for streaming Console/TSV output or JSON array assembly.
pub(crate) struct Entry<'a> {
    pub(crate) path: &'a Path,
    pub(crate) computed: Option<&'a DirectoryChecksum>,
    pub(crate) error: Option<&'a anyhow::Error>,
    pub(crate) error_json: Option<error::json::Error>,
}

impl Entry<'_> {
    fn directory(&self) -> &Path {
        self.computed
            .map(DirectoryChecksum::directory)
            .unwrap_or(self.path)
    }

    fn content_size(&self) -> Option<u128> {
        self.computed.map(|computed| {
            computed
                .manifest()
                .files()
                .iter()
                .map(|file| u128::from(file.size()))
                .sum::<u128>()
        })
    }

    /// Streams one directory checksum block in Console mode.
    pub(crate) fn write_console(
        &self,
        out: &mut impl Write,
        mode: ConsoleMode,
        details: bool,
        first: bool,
    ) -> io::Result<()> {
        let style = mode.style();
        let status = if self.computed.is_some() {
            "ok"
        } else {
            "failed"
        };
        let directory = self.directory();
        let total = self.content_size();
        {
            let mut console = ConsoleWriter::new(out);
            if mode == ConsoleMode::Interactive || !first {
                writeln!(console)?;
            }
            writeln!(
                console,
                "Directory: {}",
                style.muted(text(&directory.to_string_lossy()))
            )?;
            let mut fields = console.subwriter();
            let state = if self.computed.is_some() {
                style.success(status)
            } else {
                style.danger(status)
            };
            writeln!(fields, "Status: {state}")?;
            if let Some(computed) = self.computed {
                writeln!(
                    fields,
                    "Checksum: {}",
                    style.primary(computed.manifest().checksum())
                )?;
                writeln!(fields, "Files: {}", computed.manifest().files().len())?;
                writeln!(fields, "Size: {}", size(total.unwrap(), &style))?;
            }
        }
        if details && let Some(computed) = self.computed {
            write_manifest_details(out, computed.manifest(), mode)?;
        }
        Ok(())
    }

    /// Streams one escaped TSV row for this directory.
    pub(crate) fn write_tsv_row(
        &self,
        out: &mut impl Write,
        columns: &[ChecksumColumn],
    ) -> io::Result<()> {
        let directory = self.directory().to_string_lossy();
        let status = if self.computed.is_some() {
            "ok"
        } else {
            "failed"
        };
        let checksum = self
            .computed
            .map(|computed| computed.manifest().checksum().to_string())
            .unwrap_or_default();
        let files = self
            .computed
            .map(|computed| computed.manifest().files().len().to_string())
            .unwrap_or_default();
        let total = self
            .content_size()
            .map(|bytes| bytes.to_string())
            .unwrap_or_default();
        let error_cell = error_summary_cell(self.error);
        write_columns_row(out, columns, |col| match col {
            ChecksumColumn::Directory => Cow::Borrowed(directory.as_ref()),
            ChecksumColumn::Checksum => Cow::Borrowed(checksum.as_str()),
            ChecksumColumn::Status => Cow::Borrowed(status),
            ChecksumColumn::Files => Cow::Borrowed(files.as_str()),
            ChecksumColumn::Size => Cow::Borrowed(total.as_str()),
            ChecksumColumn::Error => Cow::Borrowed(error_cell.as_ref()),
        })
    }

    /// Projects this entry into its stable JSON array element.
    pub(crate) fn to_json_item(&self) -> json::Item {
        use json::item::Status;

        let directory = self.directory().to_string_lossy().into_owned();
        match self.computed {
            Some(computed) => json::Item {
                directory,
                status: Status::Ok,
                checksum: Some(computed.manifest().checksum().to_string()),
                file_count: Some(computed.manifest().files().len()),
                size: self.content_size(),
                files: Some(
                    computed
                        .manifest()
                        .files()
                        .iter()
                        .map(file_record_to_json)
                        .collect(),
                ),
                error: None,
            },
            None => json::Item {
                directory,
                status: Status::Failed,
                checksum: None,
                file_count: None,
                size: None,
                files: None,
                error: self.error_json.clone(),
            },
        }
    }
}

/// Unified batch output model for `mods backup checksum` (`Console`, `TSV`, and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) items: &'a [Entry<'a>],
    pub(crate) details: bool,
}

/// Stable JSON wire specification for `mods backup checksum --json`.
pub(crate) mod json {
    use super::shared;
    use crate::output::{json::JsonOutput, shared::error};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Per-directory JSON array element for `mcpm-tools mods backup checksum --json`.
        pub(crate) struct Item {
            directory: String,
            status: #[serde(rename_all = "snake_case")] enum {
                Ok,
                Failed,
            },
            checksum: Option<String>,
            file_count: Option<usize>,
            size: Option<u128>,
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
    type Column = ChecksumColumn;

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
