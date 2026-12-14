//! Refresh presentation coordinator delegating Console and JSON rendering to `output::cache::refresh`.

use std::io::Write;

use anyhow::Result;
use kacco::operations::{
    cache::refresh::{IdentReceipt, MetaReceipt},
    mods::identification::{QueryStatus, QuerySummary},
};
use kacco_exec::error::PortableError;
use kacco_lib::local::cache::hash::Blake3Hash;

use crate::output::{
    self, ConsoleMode, OutputFormat, ToConsole,
    cache::refresh::{
        IdentDetails, IdentOutput, IdentSummary, MetaDetails, MetaOutput, MetaSummary, ShortRow,
    },
};

pub(super) struct Presentation<'a> {
    out: &'a mut dyn Write,
    format: OutputFormat,
    console_mode: ConsoleMode,
    mode: Mode,
    written: bool,
    short: bool,
    details: bool,
    selected_count: usize,
    meta_entries: Vec<(Blake3Hash, Result<MetaReceipt, PortableError>)>,
    ident_entries: Vec<(Blake3Hash, Result<IdentReceipt, PortableError>)>,
    ident_succeeded: usize,
    ident_partial_failed: usize,
    ident_failed: usize,
}

impl<'a> Presentation<'a> {
    pub(super) fn new(
        out: &'a mut dyn Write,
        format: OutputFormat,
        short: bool,
        details: bool,
    ) -> Self {
        let mode = match format {
            OutputFormat::Json => Mode::Json,
            OutputFormat::Console => Mode::Details,
            OutputFormat::Tsv | OutputFormat::Tui => {
                unreachable!("cache refresh supports only Console and JSON")
            }
        };
        Self {
            out,
            format,
            console_mode: output::console_mode(),
            mode,
            written: false,
            short,
            details,
            selected_count: 0,
            meta_entries: Vec::new(),
            ident_entries: Vec::new(),
            ident_succeeded: 0,
            ident_partial_failed: 0,
            ident_failed: 0,
        }
    }

    pub(super) fn is_json(&self) -> bool {
        self.format == OutputFormat::Json
    }

    pub(super) fn selected(&mut self, count: usize) {
        self.selected_count = count;
        let short_threshold = crate::config::get()
            .cli
            .output
            .cache_refresh_short_threshold;
        self.mode = match self.format {
            OutputFormat::Json => Mode::Json,
            OutputFormat::Console => {
                if self.short || (!self.details && count > short_threshold) {
                    Mode::Short
                } else {
                    Mode::Details
                }
            }
            OutputFormat::Tsv | OutputFormat::Tui => {
                unreachable!("cache refresh supports only Console and JSON")
            }
        };
    }

    pub(super) fn meta_succeeded(&mut self, id: Blake3Hash, receipt: MetaReceipt) -> Result<()> {
        match self.mode {
            Mode::Json => {
                self.meta_entries.push((id, Ok(receipt)));
            }
            Mode::Short => {
                ShortRow {
                    id,
                    status: QueryStatus::Success,
                }
                .to_console(&mut self.out, self.console_mode)?;
                self.out.flush()?;
                self.written = true;
            }
            Mode::Details => {
                if self.written {
                    writeln!(self.out)?;
                }
                MetaDetails { receipt: &receipt }.to_console(&mut self.out, self.console_mode)?;
                self.out.flush()?;
                self.written = true;
            }
        }
        Ok(())
    }

    pub(super) fn meta_failed(&mut self, id: Blake3Hash, error: PortableError) -> Result<()> {
        match self.mode {
            Mode::Json => {
                self.meta_entries.push((id, Err(error)));
            }
            Mode::Short => {
                ShortRow {
                    id,
                    status: QueryStatus::Failed,
                }
                .to_console(&mut self.out, self.console_mode)?;
                self.out.flush()?;
                self.written = true;
            }
            Mode::Details => {
                if self.written {
                    writeln!(self.out)?;
                }
                ShortRow {
                    id,
                    status: QueryStatus::Failed,
                }
                .to_console(&mut self.out, self.console_mode)?;
                self.out.flush()?;
                self.written = true;
            }
        }
        Ok(())
    }

    pub(super) fn finish_meta(
        &mut self,
        loaders: &[String],
        force: bool,
        succeeded: usize,
        failed: usize,
    ) -> Result<()> {
        match self.mode {
            Mode::Json => {
                output::json::write_value(
                    &mut self.out,
                    &MetaOutput {
                        loaders,
                        force,
                        total: self.selected_count,
                        succeeded,
                        failed,
                        entries: &self.meta_entries,
                    },
                )?;
                self.out.flush()?;
            }
            Mode::Short | Mode::Details => {
                MetaSummary {
                    total: self.selected_count,
                    succeeded,
                    failed,
                }
                .to_console(&mut self.out, self.console_mode)?;
                self.out.flush()?;
            }
        }
        Ok(())
    }

    pub(super) fn ident_entry(&mut self, id: Blake3Hash, receipt: IdentReceipt) -> Result<()> {
        let overall = receipt.overall_status();
        match overall {
            QueryStatus::Success => self.ident_succeeded += 1,
            QueryStatus::PartialFailed => self.ident_partial_failed += 1,
            QueryStatus::Failed => self.ident_failed += 1,
        }
        match self.mode {
            Mode::Json => {
                self.ident_entries.push((id, Ok(receipt)));
            }
            Mode::Short => {
                ShortRow {
                    id,
                    status: overall,
                }
                .to_console(&mut self.out, self.console_mode)?;
                self.out.flush()?;
                self.written = true;
            }
            Mode::Details => {
                if self.written {
                    writeln!(self.out)?;
                }
                IdentDetails { receipt: &receipt }.to_console(&mut self.out, self.console_mode)?;
                self.out.flush()?;
                self.written = true;
            }
        }
        Ok(())
    }

    pub(super) fn ident_failed(&mut self, id: Blake3Hash, error: PortableError) -> Result<()> {
        self.ident_failed += 1;
        match self.mode {
            Mode::Json => {
                self.ident_entries.push((id, Err(error)));
            }
            Mode::Short => {
                ShortRow {
                    id,
                    status: QueryStatus::Failed,
                }
                .to_console(&mut self.out, self.console_mode)?;
                self.out.flush()?;
                self.written = true;
            }
            Mode::Details => {
                if self.written {
                    writeln!(self.out)?;
                }
                ShortRow {
                    id,
                    status: QueryStatus::Failed,
                }
                .to_console(&mut self.out, self.console_mode)?;
                self.out.flush()?;
                self.written = true;
            }
        }
        Ok(())
    }

    pub(super) fn finish_ident(
        &mut self,
        sources: &[&'static str],
        force: bool,
        summary: &QuerySummary,
        publication_failed: usize,
    ) -> Result<()> {
        match self.mode {
            Mode::Json => {
                output::json::write_value(
                    &mut self.out,
                    &IdentOutput {
                        sources,
                        force,
                        summary,
                        publication_failed,
                        entries: &self.ident_entries,
                    },
                )?;
                self.out.flush()?;
            }
            Mode::Short | Mode::Details => {
                IdentSummary {
                    total: self.selected_count,
                    succeeded: self.ident_succeeded,
                    partial_failed: self.ident_partial_failed,
                    failed: self.ident_failed,
                }
                .to_console(&mut self.out, self.console_mode)?;
                self.out.flush()?;
            }
        }
        Ok(())
    }
}

enum Mode {
    Json,
    Short,
    Details,
}
