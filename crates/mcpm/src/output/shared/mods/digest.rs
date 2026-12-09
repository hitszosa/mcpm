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
        ConsoleMode, ModeSpec, OutputFormat, ToConsole, ToJson, ToTsv, TsvColumn, console_mode,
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

/// Batch output model for `mods digest` (`Console`, `TSV`, `JSON`).
#[allow(dead_code)] // Re-exported in leaf mirrors and exercised by unit tests; streaming command uses Presentation
pub(crate) struct Output<'a> {
    pub(crate) items: &'a [Item<'a>],
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        for (index, item) in self.items.iter().enumerate() {
            if index > 0 {
                writeln!(out)?;
            }
            item.to_console(out, mode)?;
        }
        Ok(())
    }
}

impl ToTsv for Output<'_> {
    type Column = DigestColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        write_columns_header(out, headers, columns)?;
        for item in self.items {
            write_tsv_item(out, item, columns)?;
        }
        Ok(())
    }
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::DigestItem>;

    fn to_json(&self) -> Self::Spec {
        self.items.iter().map(ToJson::to_json).collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_json_tsv_and_plain_console_include_errors_and_preserve_order() {
        let ok = FileSummary {
            size: 1_048_576,
            sha1: "a9993e364706816aba3e25717850c26c9cd0d89d".into(),
            sha256: None,
            murmur2: Some(2_587_093_961),
        };
        let err = PortableError::from(anyhow::anyhow!("failed to open local file \"missing.jar\""));

        let items = [
            Item {
                path: Path::new("good.jar"),
                outcome: Ok(&ok),
                murmur2: true,
            },
            Item {
                path: Path::new("missing.jar"),
                outcome: Err(&err),
                murmur2: true,
            },
        ];
        let batch = Output { items: &items };

        // JSON: 5 fields including error
        let mut json_buf = Vec::new();
        crate::output::json::write_value(&mut json_buf, &batch).unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&json_buf).unwrap();
        assert_eq!(parsed.as_array().unwrap().len(), 2);
        assert_eq!(parsed[0]["file"], "good.jar");
        assert_eq!(parsed[0]["size"], 1_048_576);
        assert_eq!(parsed[0]["sha1"], "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(parsed[0]["murmur2"], 2_587_093_961u64);
        assert!(parsed[0]["error"].is_null());
        assert_eq!(parsed[1]["file"], "missing.jar");
        assert!(parsed[1]["size"].is_null());
        assert!(parsed[1]["sha1"].is_null());
        assert!(parsed[1]["murmur2"].is_null());
        assert_eq!(parsed[1]["error"], "failed to open local file \"missing.jar\"");

        // TSV: 4 columns with blanks on error
        let mut tsv_buf = Vec::new();
        batch.to_tsv(&mut tsv_buf, DigestColumn::DEFAULTS, true).unwrap();
        assert_eq!(
            String::from_utf8(tsv_buf).unwrap(),
            concat!(
                "file\tsize\tsha1\tmurmur2\n",
                "good.jar\t1048576\ta9993e364706816aba3e25717850c26c9cd0d89d\t2587093961\n",
                "missing.jar\t\t\t\n",
            )
        );

        // Plain Console: zero ANSI, exact bytes and error message
        let mut plain_buf = Vec::new();
        batch.to_console(&mut plain_buf, ConsoleMode::Plain).unwrap();
        assert_eq!(
            String::from_utf8(plain_buf).unwrap(),
            concat!(
                "File: good.jar\n",
                "  Size: 1.00MiB (1048576 bytes)\n",
                "  SHA-1: a9993e364706816aba3e25717850c26c9cd0d89d\n",
                "  Murmur2: 2587093961\n",
                "\n",
                "File: missing.jar\n",
                "  Error: failed to open local file \"missing.jar\"\n",
            )
        );
    }
}
