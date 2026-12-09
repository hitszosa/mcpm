//! Shared digest options and ordered presentation for literal and server-selected files.

use std::{io, num::NonZeroUsize, sync::Arc};

use anyhow::{Context, Result, ensure};
use clap::Args;
use kacco::operations::mods::{
    digest::{Digest, DigestEvent, DigestInput, DigestTarget},
    loading::scan,
};
use kacco_exec::{error::PortableError, service::Executor};
use kacco_lib::source::{FileSummary, SummaryRequirements};

use super::scan_output::ScanOutput;
use crate::{
    commands::CommandOutcome,
    output::{
        OutputFormat, TsvArgs,
        shared::mods::digest::{DigestColumn, Presentation},
    },
    progress::Progress,
};

#[derive(Debug, Args)]
pub(in crate::commands) struct Options {
    /// Also compute the CurseForge-compatible Murmur2 fingerprint.
    #[arg(long)]
    murmur2: bool,
    /// Maximum concurrent unique files, including selection indexing; use 1 for sequential processing.
    #[arg(short = 'p', long, value_name = "COUNT")]
    parallelism: Option<NonZeroUsize>,
    #[command(flatten)]
    tsv: TsvArgs<DigestColumn>,
}

pub(in crate::commands) async fn run(
    executor: &Executor,
    target: DigestTarget,
    options: Options,
    format: OutputFormat,
) -> Result<CommandOutcome> {
    let mut stream = executor
        .call::<Digest>(DigestInput {
            target,
            requirements: SummaryRequirements {
                murmur2: options.murmur2,
                ..Default::default()
            },
            parallelism: options.parallelism.map(NonZeroUsize::get),
        })
        .await?;
    let columns = options.tsv.selected(DigestColumn::DEFAULTS);
    let mut display = Presentation::new(
        io::stdout().lock(),
        format,
        options.murmur2,
        options.tsv.headers(),
        columns,
    );
    let mut paths = Vec::new();
    let mut outcomes: Vec<Option<Arc<Result<FileSummary, PortableError>>>> = Vec::new();
    let mut next = 0;
    let mut failed = None;
    let selection = ScanOutput::default();
    let mut selection_errors = Vec::new();
    let mut progress: Option<Progress> = None;
    let mut completed = 0;
    while let Some(event) = stream.next().await {
        match event? {
            DigestEvent::Selection(event) => {
                if format == OutputFormat::Json {
                    if let scan::Event::Diagnostic { error } = event {
                        selection_errors.push(error.into_inner());
                    }
                } else {
                    selection.event(event)?;
                }
            }
            DigestEvent::Loading { .. } => {}
            DigestEvent::Prepared { paths: prepared } => {
                outcomes.resize_with(prepared.len(), || None);
                paths = prepared;
                if !paths.is_empty() {
                    let active = Progress::new("Computing file digests...", "Computing digests");
                    active.set_total(paths.len());
                    progress = Some(active);
                }
            }
            DigestEvent::Item { indices, outcome } => {
                if format != OutputFormat::Json
                    && let Err(error) = &outcome
                {
                    match &progress {
                        Some(progress) => progress.report(error.as_inner()),
                        None => crate::diagnostics::error(error.as_inner()),
                    }
                }
                completed += indices.len();
                if let Some(progress) = &progress {
                    progress.set_position(completed);
                }
                let outcome = Arc::new(outcome);
                for index in indices {
                    outcomes[index] = Some(Arc::clone(&outcome));
                }
                while next < outcomes.len() {
                    let Some(outcome) = outcomes[next].take() else {
                        break;
                    };
                    match &progress {
                        Some(progress) => {
                            progress.suspend(|| {
                                display.file(&paths[next], outcome.as_ref().as_ref())
                            })?;
                        }
                        None => display.file(&paths[next], outcome.as_ref().as_ref())?,
                    }
                    next += 1;
                }
            }
            DigestEvent::Done {
                failed: count,
                selection_failed,
                ..
            } => {
                progress.take();
                failed = Some((count, selection_failed));
            }
        }
    }
    let (failed, selection_failed) = failed.context("file digests ended without a summary")?;
    ensure!(
        next == paths.len(),
        "file digests ended before all results arrived"
    );
    display.finish()?;
    if format == OutputFormat::Json {
        if selection_failed > 0 {
            let summary = format!(
                "{selection_failed} server mod selection failures; {failed} file digests could not be computed"
            );
            let error = match crate::output::json::fold_errors(selection_errors) {
                Some(folded) => folded.context(summary),
                None => anyhow::anyhow!(summary),
            };
            return Err(if executor.is_remote() {
                crate::diagnostics::RemoteError::wrap(error)
            } else {
                error
            });
        }
        if failed > 0 {
            return Ok(CommandOutcome::Exited(1));
        }
        return Ok(CommandOutcome::Completed);
    }
    ensure!(
        selection_failed == 0,
        "{selection_failed} server mod selection failures; {failed} file digests could not be computed"
    );
    ensure!(failed == 0, "{failed} file digests could not be computed");
    Ok(CommandOutcome::Completed)
}
