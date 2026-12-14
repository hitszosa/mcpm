//! Shared output contract (`Console`, `TSV`, `JSON`) for standalone and server-scoped `mods digest`.

use std::{
    io::{self, Write},
    path::Path,
};

use anyhow::{Context, Result};
use clap::ValueEnum;
use kacco_exec::error::PortableError;
use kacco_lib::source::FileSummary;

use crate::{
    display::{console::ConsoleWriter, size::size, style::text},
    output::{
        ConsoleMode, ModeSpec, OutputFormat, ToConsole, ToJson, TsvColumn, console_mode,
        tsv::{write_columns_header, write_columns_row},
    },
};

/// Supported output modes for `mods digest` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Selectable TSV columns for `mods digest` (all 4 included by default).
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum DigestColumn {
    File,
    Size,
    Sha1,
    Murmur2,
}

impl DigestColumn {
    /// Default TSV columns for `mods digest` (all 4 columns).
    pub(crate) const DEFAULTS: &'static [Self] = <Self as TsvColumn>::ALL;
}

impl TsvColumn for DigestColumn {
    const ALL: &'static [Self] = &[Self::File, Self::Size, Self::Sha1, Self::Murmur2];

    fn name(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Size => "size",
            Self::Sha1 => "sha1",
            Self::Murmur2 => "murmur2",
        }
    }
}

/// Stable JSON wire specifications for `mods digest --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level element of `mods digest --json` array.
        pub(crate) struct DigestItem {
            file: String,
            size: Option<u64>,
            sha1: Option<String>,
            murmur2: Option<u32>,
            error: Option<String>,
        }
    }

    impl JsonOutput for DigestItem {}
}

/// Single ordered digest item model (`Console` and `JSON`).
pub(crate) struct Item<'a> {
    pub(crate) path: &'a Path,
    pub(crate) outcome: Result<&'a FileSummary, &'a PortableError>,
    pub(crate) murmur2: bool,
}

impl Item<'_> {
    fn error_message(error: &PortableError) -> String {
        crate::diagnostics::capture(error.as_inner()).0.message
    }
}

impl ToConsole for Item<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut console = ConsoleWriter::new(out);
        writeln!(
            console,
            "File: {}",
            style.muted(text(&self.path.to_string_lossy()))
        )?;
        let mut fields = console.subwriter();
        match self.outcome {
            Ok(summary) => {
                writeln!(fields, "Size: {}", size(u128::from(summary.size), &style))?;
                writeln!(fields, "SHA-1: {}", style.primary(&summary.sha1))?;
                if self.murmur2
                    && let Some(fingerprint) = summary.murmur2
                {
                    writeln!(fields, "Murmur2: {}", style.primary(fingerprint))?;
                }
            }
            Err(error) => {
                let message = Self::error_message(error);
                writeln!(fields, "{}", style.danger(format!("Error: {}", text(&message))))?;
            }
        }
        Ok(())
    }
}

impl ToJson for Item<'_> {
    type Spec = json::DigestItem;

    fn to_json(&self) -> Self::Spec {
        match self.outcome {
            Ok(summary) => json::DigestItem {
                file: self.path.to_string_lossy().into_owned(),
                size: Some(summary.size),
                sha1: Some(summary.sha1.clone()),
                murmur2: self.murmur2.then_some(summary.murmur2).flatten(),
                error: None,
            },
            Err(error) => json::DigestItem {
                file: self.path.to_string_lossy().into_owned(),
                size: None,
                sha1: None,
                murmur2: None,
                error: Some(Self::error_message(error)),
            },
        }
    }
}

fn write_tsv_item(
    out: &mut impl Write,
    item: &Item<'_>,
    columns: &[DigestColumn],
) -> io::Result<()> {
    let summary = item.outcome.ok();
    let file_str = item.path.to_string_lossy();
    let size_str = summary.map(|s| s.size.to_string()).unwrap_or_default();
    let sha1_str = summary.map(|s| s.sha1.as_str()).unwrap_or("");
    let murmur2_str = summary
        .filter(|_| item.murmur2)
        .and_then(|s| s.murmur2)
        .map(|value| value.to_string())
        .unwrap_or_default();
    write_columns_row(out, columns, |column| match column {
        DigestColumn::File => file_str.as_ref(),
        DigestColumn::Size => size_str.as_str(),
        DigestColumn::Sha1 => sha1_str,
        DigestColumn::Murmur2 => murmur2_str.as_str(),
    })
}

/// Ordered streaming presenter for `mods digest` across Console, TSV, and JSON.
pub(crate) struct Presentation<W: Write> {
    output: W,
    format: OutputFormat,
    murmur2: bool,
    headers: bool,
    columns: Vec<DigestColumn>,
    printed: bool,
    header_written: bool,
    json_items: Vec<json::DigestItem>,
}

impl<W: Write> Presentation<W> {
    pub(crate) fn new(
        output: W,
        format: OutputFormat,
        murmur2: bool,
        headers: bool,
        columns: Vec<DigestColumn>,
    ) -> Self {
        Self {
            output,
            format,
            murmur2,
            headers,
            columns,
            printed: false,
            header_written: false,
            json_items: Vec::new(),
        }
    }

    fn ensure_tsv_header(&mut self) -> Result<()> {
        if !self.header_written && self.format == OutputFormat::Tsv {
            write_columns_header(&mut self.output, self.headers, &self.columns)
                .context("failed to write digest TSV headers")?;
            self.header_written = true;
        }
        Ok(())
    }

    pub(crate) fn file(
        &mut self,
        path: &Path,
        outcome: Result<&FileSummary, &PortableError>,
    ) -> Result<()> {
        let item = Item {
            path,
            outcome,
            murmur2: self.murmur2,
        };
        match self.format {
            OutputFormat::Json => {
                self.json_items.push(item.to_json());
            }
            OutputFormat::Tsv => {
                self.ensure_tsv_header()?;
                write_tsv_item(&mut self.output, &item, &self.columns)
                    .context("failed to write digest TSV row")?;
                self.printed = true;
                self.output.flush()?;
            }
            OutputFormat::Console => {
                if self.printed {
                    writeln!(self.output)?;
                }
                item.to_console(&mut self.output, console_mode())?;
                self.printed = true;
                self.output.flush()?;
            }
            OutputFormat::Tui => {
                unreachable!("mods digest does not support TUI format")
            }
        }
        Ok(())
    }

    pub(crate) fn finish(&mut self) -> Result<()> {
        match self.format {
            OutputFormat::Json => {
                crate::output::json::write(&mut self.output, &self.json_items)
                    .context("failed to write digest JSON output")?;
                self.output.flush()?;
            }
            OutputFormat::Tsv => {
                self.ensure_tsv_header()?;
                self.output.flush()?;
            }
            OutputFormat::Console => {
                self.output.flush()?;
            }
            OutputFormat::Tui => {
                unreachable!("mods digest does not support TUI format")
            }
        }
        Ok(())
    }
}
