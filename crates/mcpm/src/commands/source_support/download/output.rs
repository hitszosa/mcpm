//! Console field groups and escaped Raw TSV presentation for Mod downloads.

use std::io::Write;

use anyhow::Result;
use mcpm_backend::operations::mods::source::download::DownloadedRecord;
use mcpm_rich::rich;

use crate::{
    display::{
        console::ConsoleWriter,
        rich::line,
        size::size,
        style::{OutputStyle, text, tsv},
    },
    terminal,
};

/// Formats completed Mod download records for Console and Raw stdout modes.
pub(super) struct Presentation<W: Write> {
    output: W,
    headers: bool,
    printed: bool,
}

impl<W: Write> Presentation<W> {
    pub(super) fn new(output: W, headers: bool) -> Self {
        Self {
            output,
            headers,
            printed: false,
        }
    }

    pub(super) fn record(&mut self, record: &DownloadedRecord) -> Result<()> {
        if terminal::stdout_is_tty() {
            let style = OutputStyle::new();
            let mut console = ConsoleWriter::new(&mut self.output);
            if self.printed {
                writeln!(console)?;
            }
            let title = record.project_name.as_deref().unwrap_or(&record.filename);
            if let Some(version) = &record.version {
                writeln!(
                    console,
                    "{} {}",
                    style.primary(text(title)),
                    style.muted(format!("({})", text(version)))
                )?;
            } else {
                writeln!(console, "{}", style.primary(text(title)))?;
            }
            let mut fields = console.subwriter();
            if record.project_name.is_some() {
                writeln!(fields, "File: {}", style.important(text(&record.filename)))?;
            }
            writeln!(
                fields,
                "Source: {} {} {}",
                style.source(&record.source.0, &text(&record.source.0)),
                text(&record.reference.project.id.0),
                style.muted(format!("@file:{}", text(&record.reference.id.0)))
            )?;
            writeln!(fields, "Size: {}", size(u128::from(record.size), &style))?;
            writeln!(
                fields,
                "Path: {}",
                style.muted(text(&record.path.to_string_lossy()))
            )?;
        } else {
            if self.headers && !self.printed {
                writeln!(
                    self.output,
                    "input\tsource\tproject_id\tproject_name\tversion\tfile_id\tfilename\tsize\tpath"
                )?;
            }
            writeln!(
                self.output,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                tsv(&record.input),
                tsv(&record.source.0),
                tsv(&record.reference.project.id.0),
                tsv(record.project_name.as_deref().unwrap_or("")),
                tsv(record.version.as_deref().unwrap_or("")),
                tsv(&record.reference.id.0),
                tsv(&record.filename),
                record.size,
                tsv(&record.path.to_string_lossy())
            )?;
        }
        self.printed = true;
        self.output.flush()?;
        Ok(())
    }

    pub(super) fn finish(
        &mut self,
        verb_past: &str,
        succeeded: usize,
        failed: usize,
    ) -> Result<()> {
        if terminal::stdout_is_tty() {
            let style = OutputStyle::new();
            let mut console = ConsoleWriter::new(&mut self.output);
            if self.printed {
                writeln!(console)?;
            }
            let summary = if failed == 0 {
                rich!("[{verb_past} {succeeded} mod file(s).](success)")
            } else {
                rich!("[{verb_past} {succeeded} mod file(s); {failed} failed.](warning)")
            };
            writeln!(console, "{}", line(&summary, &style))?;
        }
        self.output.flush()?;
        Ok(())
    }
}
