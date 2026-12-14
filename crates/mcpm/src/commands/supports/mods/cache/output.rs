//! Console and JSON rendering and exit policy for the explicit mod caching workflow.

use std::io::{self, Write};

use anyhow::{Context, Result};
use clap::Args;

use crate::{
    commands::{
        CommandOutcome,
        supports::mods::{
            cache::{Event, Record},
            scan_output::ScanOutput,
        },
    },
    diagnostics,
    output::{
        self, OUTPUT_OPTIONS_HEADING, OutputFormat, ToConsole,
        shared::mods::cache::{FileDetails, Output, SummaryView, write_stage_success},
    },
    progress::Progress,
};

/// Presentation stays local even when cache operations execute over SSH.
#[derive(Debug, Args)]
pub(in crate::commands) struct DisplayArgs {
    /// Print per-file details in Console mode; JSON always emits per-file records.
    #[arg(long, help_heading = OUTPUT_OPTIONS_HEADING)]
    details: bool,
}

pub(in crate::commands) struct Presentation {
    format: OutputFormat,
    scan: ScanOutput,
    progress: Option<Progress>,
    failed: usize,
    details: bool,
    json_files: Vec<Record>,
    selection_errors: Vec<anyhow::Error>,
    validator: super::validation::Validator,
}

impl Presentation {
    pub fn new(args: DisplayArgs, format: OutputFormat) -> Self {
        Self {
            format,
            scan: ScanOutput::default(),
            progress: None,
            failed: 0,
            details: args.details,
            json_files: Vec::new(),
            selection_errors: Vec::new(),
            validator: Default::default(),
        }
    }

    pub fn event(&mut self, event: Event) -> Result<()> {
        self.validator.accept(&event)?;
        match event {
            Event::Selection(event) => {
                if self.format == OutputFormat::Json
                    && let kacco::operations::mods::loading::scan::Event::Diagnostic { error } =
                        event
                {
                    let inner = error.into_inner();
                    crate::logging::record_error(&inner);
                    self.selection_errors.push(inner);
                    return Ok(());
                }
                self.scan.event(event)?;
            }
            Event::Progress {
                stage,
                completed,
                total,
            } => {
                if completed == 0 && total > 0 {
                    let label = match stage {
                        super::Stage::Import => "Importing files",
                        super::Stage::Metadata => "Identifying Loader metadata",
                        super::Stage::Ident => "Identifying sources",
                    };
                    let progress = Progress::new("Preparing cache stage...", label);
                    progress.set_total(total);
                    self.progress = Some(progress);
                }
                if let Some(progress) = &self.progress {
                    progress.set_position(completed);
                }
                if completed == total {
                    self.progress.take();
                }
            }
            Event::StageDone { stage, success } => {
                if success && self.format == OutputFormat::Console {
                    let message = match stage {
                        super::Stage::Import => "Imported all selected mod files successfully.",
                        super::Stage::Metadata => {
                            "Identified Loader metadata for all selected mod files successfully."
                        }
                        super::Stage::Ident => {
                            "Identified sources for all selected mod files successfully."
                        }
                    };
                    let mut stdout = io::stdout().lock();
                    write_stage_success(&mut stdout, message, output::console_mode())
                        .context("failed to write mod cache stage status")?;
                    stdout.flush()?;
                }
            }
            Event::File(file) => {
                for error in file.errors() {
                    let inner = error.as_inner();
                    if self.format == OutputFormat::Json {
                        crate::logging::record_error(inner);
                    } else {
                        match &self.progress {
                            Some(progress) => progress.report(inner),
                            None => diagnostics::error(inner),
                        }
                    }
                }
                match self.format {
                    OutputFormat::Json => {
                        self.json_files.push(*file);
                    }
                    OutputFormat::Console => {
                        if self.details {
                            let mut stdout = io::stdout().lock();
                            FileDetails(&file)
                                .to_console(&mut stdout, output::console_mode())
                                .context("failed to write mod cache file details")?;
                            stdout.flush()?;
                        }
                    }
                    OutputFormat::Tsv | OutputFormat::Tui => {
                        unreachable!("mods cache does not support {format:?}", format = self.format)
                    }
                }
            }
            Event::Done(summary) => {
                self.failed = summary.failed();
                let mut stdout = io::stdout().lock();
                match self.format {
                    OutputFormat::Json => {
                        let report = Output {
                            files: &self.json_files,
                            selection_errors: &self.selection_errors,
                            summary: &summary,
                            details: self.details,
                        };
                        output::json::write_value(&mut stdout, &report)
                            .context("failed to write mod cache JSON output")?;
                    }
                    OutputFormat::Console => {
                        SummaryView(&summary)
                            .to_console(&mut stdout, output::console_mode())
                            .context("failed to write mod cache summary")?;
                    }
                    OutputFormat::Tsv | OutputFormat::Tui => {
                        unreachable!("mods cache does not support {format:?}", format = self.format)
                    }
                }
                stdout.flush()?;
            }
        }
        Ok(())
    }

    pub fn finish(self) -> Result<CommandOutcome> {
        self.validator.finish()?;
        if self.failed != 0 {
            return Ok(CommandOutcome::Exited(1));
        }
        Ok(CommandOutcome::Completed)
    }
}
