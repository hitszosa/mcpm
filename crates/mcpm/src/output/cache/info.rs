//! Unified output contract for `mcpm-tools cache info` (`Console`, `TSV`, and `JSON`).

use std::io::{self, Write};

use kacco::operations::cache::Entry;

use super::shared::{
    CacheColumn, cache_entry_to_json, write_entry_console, write_entry_tsv_header,
    write_entry_tsv_row,
};
use crate::{
    display::console::ConsoleWriter,
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson, ToTsv},
};

/// Supported output modes for `mcpm-tools cache info` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Shared 6-column schema for `mcpm-tools cache info`.
pub(crate) type InfoColumn = CacheColumn;

/// Default column selection for `mcpm-tools cache info` (all 6 columns).
pub(crate) const DEFAULT_COLUMNS: &[InfoColumn] = &InfoColumn::ALL;

/// Single streamed row for `mcpm-tools cache info`.
pub(crate) struct Row<'a> {
    pub(crate) entry: &'a Entry,
    pub(crate) columns: &'a [InfoColumn],
}

/// Complete batch view for `mcpm-tools cache info` (`Console`, `TSV`, `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) entries: &'a [Entry],
    pub(crate) columns: &'a [InfoColumn],
    pub(crate) decoded_metadatas: bool,
}

/// Stable JSON wire contract for `mcpm-tools cache info --json`.
pub(crate) mod json {
    pub(crate) use super::super::shared::json::CacheEntry as InfoItem;
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::InfoItem>;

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
        write_entry_console(&mut out, self.entry, self.columns, mode)
    }
}

impl ToTsv for Row<'_> {
    type Column = InfoColumn;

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
        for (index, entry) in self.entries.iter().enumerate() {
            if index > 0 {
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
    type Column = InfoColumn;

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
    columns: &[InfoColumn],
) -> io::Result<()> {
    write_entry_tsv_header(out, headers, columns)
}
