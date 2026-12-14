//! Unified output contract for `mcpm-tools cache list` (`Console`, `TSV`, and `JSON`).

use std::io::{self, Write};

use kacco::operations::cache::Entry;

use super::shared::{
    CacheColumn, cache_entry_to_json, write_entry_console, write_entry_tsv_header,
    write_entry_tsv_row, write_single_entry, write_single_header,
};
use crate::{
    display::console::ConsoleWriter,
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson, ToTsv},
};

/// Supported output modes for `mcpm-tools cache list` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Shared 6-column schema for `mcpm-tools cache list`.
pub(crate) type ListColumn = CacheColumn;

/// Default column selection for `mcpm-tools cache list` without `--details`.
pub(crate) const DEFAULT_COLUMNS: &[ListColumn] = &[ListColumn::Blake3];

/// Single streamed row for `mcpm-tools cache list`.
pub(crate) struct Row<'a> {
    pub(crate) entry: &'a Entry,
    pub(crate) columns: &'a [ListColumn],
}

/// Complete batch view for `mcpm-tools cache list` (`Console`, `TSV`, `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) entries: &'a [Entry],
    pub(crate) columns: &'a [ListColumn],
    pub(crate) explicit_columns: bool,
    pub(crate) decoded_metadatas: bool,
}

/// Stable JSON wire contract for `mcpm-tools cache list --json`.
pub(crate) mod json {
    pub(crate) use super::super::shared::json::CacheEntry as ListItem;
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::ListItem>;

    fn to_json(&self) -> Self::Spec {
        self.entries
            .iter()
            .map(|entry| cache_entry_to_json(entry, self.decoded_metadatas))
            .collect()
    }
}

impl ToConsole for Row<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let mut out = ConsoleWriter::new(out);
        if self.columns.len() == 1 {
            write_single_entry(&mut out, self.entry, self.columns[0], mode)
        } else {
            write_entry_console(&mut out, self.entry, self.columns, mode)
        }
    }
}

impl ToTsv for Row<'_> {
    type Column = ListColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        write_entry_tsv_header(out, headers, columns)?;
        write_entry_tsv_row(out, self.entry, columns)
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        if self.columns.len() == 1 {
            write_single_header(out, self.columns[0], self.explicit_columns, mode)?;
        }
        for (index, entry) in self.entries.iter().enumerate() {
            if index > 0 && self.columns.len() > 1 {
                writeln!(out)?;
            }
            Row {
                entry,
                columns: self.columns,
            }
            .to_console(out, mode)?;
        }
        Ok(())
    }
}

impl ToTsv for Output<'_> {
    type Column = ListColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        write_entry_tsv_header(out, headers, columns)?;
        for entry in self.entries {
            write_entry_tsv_row(out, entry, columns)?;
        }
        Ok(())
    }
}

pub(crate) fn write_tsv_header(
    out: &mut impl Write,
    headers: bool,
    columns: &[ListColumn],
) -> io::Result<()> {
    write_entry_tsv_header(out, headers, columns)
}

pub(crate) fn write_console_single_header(
    out: &mut impl Write,
    column: ListColumn,
    explicit: bool,
    mode: ConsoleMode,
) -> io::Result<()> {
    write_single_header(out, column, explicit, mode)
}
