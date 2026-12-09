//! Output contract and Console/TSV/JSON renderers for `mcpm stash info`.

use std::{
    borrow::Cow,
    io::{self, Write},
};

use clap::ValueEnum;
use kacco::operations::server::stash::{ManifestSnapshot, StashSnapshot};

use crate::{
    display::{console::ConsoleWriter, style::text},
    output::{
        ConsoleMode, ModeSpec, ToConsole, ToJson, ToTsv, TsvColumn,
        tsv::{write_columns_header, write_columns_row},
    },
};

use super::shared::format_size;

/// Supported output modes for `mcpm stash info` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Selectable columns for `mcpm stash info` (`-C <NITHBPCFS>`, `--columns`, `--column`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum InfoColumn {
    Name,
    Id,
    Time,
    Head,
    Backup,
    Path,
    Checksum,
    Files,
    Size,
}

impl InfoColumn {
    /// Compact `-C` single-letter identifier.
    pub(crate) const fn letter(self) -> char {
        match self {
            Self::Name => 'N',
            Self::Id => 'I',
            Self::Time => 'T',
            Self::Head => 'H',
            Self::Backup => 'B',
            Self::Path => 'P',
            Self::Checksum => 'C',
            Self::Files => 'F',
            Self::Size => 'S',
        }
    }

    /// Whether populating this column requires reading the snapshot backup manifest.
    pub(crate) const fn needs_manifest(self) -> bool {
        matches!(self, Self::Checksum | Self::Files | Self::Size)
    }
}

impl TsvColumn for InfoColumn {
    const ALL: &'static [Self] = &[
        Self::Name,
        Self::Id,
        Self::Time,
        Self::Head,
        Self::Backup,
        Self::Path,
        Self::Checksum,
        Self::Files,
        Self::Size,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Id => "id",
            Self::Time => "time",
            Self::Head => "head",
            Self::Backup => "backup",
            Self::Path => "path",
            Self::Checksum => "checksum",
            Self::Files => "files",
            Self::Size => "size",
        }
    }
}

/// One detailed snapshot row for `mcpm stash info`.
pub(crate) struct Row {
    pub(crate) stash: StashSnapshot,
    pub(crate) head: Option<bool>,
    pub(crate) backup_path: String,
    pub(crate) manifest: Option<ManifestSnapshot>,
}

impl Row {
    fn total_size(&self) -> Option<u128> {
        self.manifest
            .as_ref()
            .map(|manifest| manifest.files.iter().map(|file| u128::from(file.size)).sum())
    }

    fn field(&self, column: InfoColumn) -> Cow<'_, str> {
        match column {
            InfoColumn::Name => Cow::Borrowed(&self.stash.name),
            InfoColumn::Id => Cow::Owned(self.stash.id.to_string()),
            InfoColumn::Time => Cow::Borrowed(&self.stash.created_at),
            InfoColumn::Head => match self.head {
                Some(true) => Cow::Borrowed("true"),
                Some(false) => Cow::Borrowed("false"),
                None => Cow::Borrowed(""),
            },
            InfoColumn::Backup => Cow::Owned(self.stash.backup_id.to_string()),
            InfoColumn::Path => Cow::Borrowed(&self.backup_path),
            InfoColumn::Checksum => self
                .manifest
                .as_ref()
                .map_or(Cow::Borrowed(""), |m| Cow::Borrowed(&m.checksum)),
            InfoColumn::Files => self
                .manifest
                .as_ref()
                .map_or(Cow::Borrowed(""), |m| Cow::Owned(m.files.len().to_string())),
            InfoColumn::Size => self
                .total_size()
                .map_or(Cow::Borrowed(""), |bytes| Cow::Owned(bytes.to_string())),
        }
    }
}

/// Unified non-interactive output model for `mcpm stash info` (`Console`, `TSV`, and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) entries: &'a [Row],
    pub(crate) columns: &'a [InfoColumn],
    pub(crate) details: bool,
}

/// Stable JSON wire specifications for `mcpm stash info --json`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, server::stash::shared};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// One JSON Array item emitted by `mcpm stash info --json`.
        pub(crate) struct InfoItem {
            #[serde(flatten)]
            snapshot: shared::json::StashSnapshot,
            head: Option<bool>,
            backup_path: String,
            checksum: Option<String>,
            file_count: Option<usize>,
            size: Option<u128>,
            files: Option<[{
                path: String,
                size: u64,
                blake3: String,
            }]>,
        }
    }

    impl JsonOutput for InfoItem {}
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::InfoItem>;

    fn to_json(&self) -> Self::Spec {
        self.entries
            .iter()
            .map(|row| {
                let (checksum, file_count, size, files) = match &row.manifest {
                    Some(manifest) => {
                        let total_size = manifest
                            .files
                            .iter()
                            .map(|file| u128::from(file.size))
                            .sum::<u128>();
                        let files = self.details.then(|| {
                            manifest
                                .files
                                .iter()
                                .map(|file| json::info_item::FilesItem {
                                    path: file.name.clone(),
                                    size: file.size,
                                    blake3: file.blake3.clone(),
                                })
                                .collect()
                        });
                        (
                            Some(manifest.checksum.clone()),
                            Some(manifest.files.len()),
                            Some(total_size),
                            files,
                        )
                    }
                    None => (None, None, None, None),
                };
                json::InfoItem {
                    snapshot: row.stash.to_json(),
                    head: row.head,
                    backup_path: row.backup_path.clone(),
                    checksum,
                    file_count,
                    size,
                    files,
                }
            })
            .collect()
    }
}

impl ToTsv for Output<'_> {
    type Column = InfoColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        write_columns_header(out, headers, columns)?;
        for entry in self.entries {
            write_columns_row(out, columns, |column| entry.field(column))?;
        }
        Ok(())
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut console = ConsoleWriter::new(out);
        if self.columns.len() == 1 {
            writeln!(console, "{}:", self.columns[0].name())?;
        }
        for (index, entry) in self.entries.iter().enumerate() {
            if index > 0 && self.columns.len() > 1 {
                writeln!(console)?;
            }
            for &column in self.columns {
                let raw = entry.field(column);
                let value = match column {
                    InfoColumn::Name => style.primary(text(&raw)),
                    InfoColumn::Time | InfoColumn::Head => style.secondary(text(&raw)),
                    InfoColumn::Size => entry
                        .total_size()
                        .map(|bytes| format_size(bytes, mode, &style))
                        .unwrap_or_default(),
                    InfoColumn::Id
                    | InfoColumn::Backup
                    | InfoColumn::Path
                    | InfoColumn::Checksum
                    | InfoColumn::Files => style.muted(text(&raw)),
                };
                if self.columns.len() == 1 {
                    writeln!(console, "{value}")?;
                } else {
                    writeln!(console, "{}: {value}", column.name())?;
                }
            }
            if self.details
                && let Some(manifest) = &entry.manifest
            {
                let mut files = console.subwriter();
                for record in &manifest.files {
                    writeln!(files, "File: {}", style.primary(text(&record.name)))?;
                    let mut fields = files.subwriter();
                    writeln!(fields, "BLAKE3: {}", style.muted(&record.blake3))?;
                    writeln!(
                        fields,
                        "Size: {}",
                        format_size(u128::from(record.size), mode, &style)
                    )?;
                }
            }
        }
        Ok(())
    }
}
