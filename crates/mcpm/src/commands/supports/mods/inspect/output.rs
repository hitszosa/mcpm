//! Console, TSV, and JSON rendering of validated inspection events and frontend exit policy.

use std::io::{self, Write};

use anyhow::{Context, Result};
use thiserror::Error;

use super::{Display, Event, File};
use crate::output::{
    OutputFormat, ToConsole, console_mode,
    shared::mods::{deps, info, scan},
};

/// Keeps diagnostics, styling, path display and final exit policy in the frontend.
pub(in crate::commands) struct Presentation<'a> {
    display: Display<'a>,
    format: OutputFormat,
    remote: bool,
    written: bool,
    header_written: bool,
    failed: usize,
    json_files: Vec<File>,
    json_errors: Vec<anyhow::Error>,
    progress: Option<crate::progress::Progress>,
}

impl<'a> Presentation<'a> {
    pub(in crate::commands) fn new(
        display: Display<'a>,
        format: OutputFormat,
        remote: bool,
    ) -> Self {
        Self {
            display,
            format,
            remote,
            written: false,
            header_written: false,
            failed: 0,
            json_files: Vec::new(),
            json_errors: Vec::new(),
            progress: None,
        }
    }

    fn ensure_tsv_header(&mut self, stdout: &mut impl Write) -> Result<()> {
        if self.header_written || self.format != OutputFormat::Tsv {
            return Ok(());
        }
        match self.display {
            Display::Info => unreachable!("mods info does not support TSV output"),
            Display::Dependencies { tsv, .. } => {
                let columns = tsv.selected(deps::DepsColumn::DEFAULTS);
                deps::write_tsv_header(stdout, tsv.headers(), &columns)
            }
        }
        .with_context(|| format!("failed to write {} TSV headers", self.display.description()))?;
        self.header_written = true;
        Ok(())
    }

    pub(in crate::commands) fn event(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Scan { completed, total } => {
                if completed == 0 {
                    tracing::debug!(total, "Started inspection scan progress");
                    let progress = crate::progress::Progress::new(
                        "Scanning mod directory...",
                        "Identifying mods",
                    );
                    progress.set_total(total);
                    self.progress = Some(progress);
                }
                if let Some(progress) = &self.progress {
                    progress.set_position(completed);
                }
                if completed == total {
                    self.progress.take();
                    tracing::debug!(total, "Completed inspection scan progress");
                }
            }
            Event::Error { error } => {
                let error = error.into_inner();
                if self.format == OutputFormat::Json {
                    self.json_errors.push(error);
                } else {
                    match &self.progress {
                        Some(progress) => progress.report(&error),
                        None => crate::diagnostics::error(&error),
                    }
                }
            }
            Event::File { file, .. } => match self.format {
                OutputFormat::Json => {
                    self.json_files.push(file);
                }
                OutputFormat::Tsv => {
                    let mut stdout = io::stdout().lock();
                    self.ensure_tsv_header(&mut stdout)?;
                    match self.display {
                        Display::Info => unreachable!("mods info does not support TSV output"),
                        Display::Dependencies { paths, tsv } => {
                            let columns = tsv.selected(deps::DepsColumn::DEFAULTS);
                            deps::write_tsv_file(
                                &mut stdout,
                                &file,
                                |outer, nested, filename| {
                                    paths.parts_with_filename(outer, nested, filename)
                                },
                                &columns,
                            )
                        }
                    }
                    .with_context(|| format!("failed to write {}", self.display.description()))?;
                    stdout
                        .flush()
                        .context("failed to flush mod inspection output")?;
                    self.written = true;
                }
                OutputFormat::Console => {
                    if matches!(self.display, Display::Info)
                        && file.metadata.is_empty()
                        && file.failed_loaders.is_empty()
                    {
                        return Ok(());
                    }
                    let mut stdout = io::stdout().lock();
                    if self.written {
                        writeln!(stdout).context("failed to write mod inspection separator")?;
                    }
                    let mode = console_mode();
                    match self.display {
                        Display::Info => info::FileConsole { file: &file }.to_console(&mut stdout, mode),
                        Display::Dependencies { paths, .. } => deps::FileConsole {
                            file: &file,
                            source_parts: |outer: &std::path::Path, nested: &[String], filename: &str| {
                                paths.parts_with_filename(outer, nested, filename)
                            },
                        }
                        .to_console(&mut stdout, mode),
                    }
                    .with_context(|| format!("failed to write {}", self.display.description()))?;
                    stdout
                        .flush()
                        .context("failed to flush mod inspection output")?;
                    self.written = true;
                }
                OutputFormat::Tui => {
                    unreachable!("{} does not support TUI output", self.display.command_name())
                }
            },
            Event::Done {
                failed,
                ignored,
                cache,
                ..
            } => {
                match self.format {
                    OutputFormat::Json => {
                        let mut stdout = io::stdout().lock();
                        match self.display {
                            Display::Info => info::write_json(&mut stdout, &self.json_files),
                            Display::Dependencies { .. } => {
                                deps::write_json(&mut stdout, &self.json_files)
                            }
                        }
                        .with_context(|| {
                            format!("failed to write {}", self.display.description())
                        })?;
                        stdout
                            .flush()
                            .context("failed to flush mod inspection output")?;
                    }
                    OutputFormat::Tsv => {
                        let mut stdout = io::stdout().lock();
                        self.ensure_tsv_header(&mut stdout)?;
                        stdout
                            .flush()
                            .context("failed to flush mod inspection output")?;
                    }
                    OutputFormat::Console => {
                        if matches!(self.display, Display::Info) {
                            let mut stdout = io::stdout().lock();
                            let mode = console_mode();
                            scan::write_loader_filtered(&mut stdout, ignored, &[], mode)
                                .context("failed to write ignored mod files summary")?;
                            if let Some(cache) = cache {
                                scan::write_cache_summary(&mut stdout, cache, mode)?;
                            }
                            stdout.flush().context("failed to flush mod information")?;
                        }
                    }
                    OutputFormat::Tui => {
                        unreachable!(
                            "{} does not support TUI output",
                            self.display.command_name()
                        )
                    }
                }
                self.failed = failed;
            }
        }
        Ok(())
    }

    pub(in crate::commands) fn finish(self) -> Result<()> {
        let failed = self.failed;
        if failed == 0 {
            return Ok(());
        }
        let summary = match self.display {
            Display::Info => InspectionError::FailedInfo { count: failed },
            Display::Dependencies { .. } => InspectionError::FailedDependencies { count: failed },
        };
        let error: anyhow::Error = if self.format == OutputFormat::Json {
            match crate::output::json::fold_errors(self.json_errors) {
                Some(folded) => folded.context(summary),
                None => summary.into(),
            }
        } else {
            summary.into()
        };
        Err(if self.remote {
            crate::diagnostics::RemoteError::wrap(error)
        } else {
            error
        })
    }
}

#[derive(Debug, Error)]
enum InspectionError {
    #[error("mod inspection completed with {count} input or identification failure(s)")]
    FailedInfo { count: usize },
    #[error("dependency inspection completed with {count} input or identification failure(s)")]
    FailedDependencies { count: usize },
}
