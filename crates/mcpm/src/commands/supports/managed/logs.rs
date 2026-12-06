//! Shared managed log inspection, tailing, cursor resume, and live follow execution flow.

use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use kacco::{
    operations::shim::{Gap, LogBatch, LogsInput, MAX_LOG_BLOCK_BYTES, SubscribeLogs},
    workspace::HostDomain,
};
use kacco_rich::rich;

use super::shim_support::{
    self,
    logs::{SourceFilter, emit_history, open_filtered},
};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    display::server::logs::LogsWriter,
    help,
    ssh::SshArgs,
};

/// Shared log selection, follow, and cursor options for managed `logs` commands.
#[derive(Debug, Args)]
pub(crate) struct LogsOptions {
    /// Follow live log output until Java exits or Ctrl+C is pressed.
    #[arg(short = 'f', long)]
    pub(crate) follow: bool,
    /// Print the final byte cursor and run id to stderr after finishing.
    #[arg(long)]
    pub(crate) print_cursor: bool,
    #[arg(
        short = 'n',
        long,
        value_name = "LINES",
        conflicts_with_all = ["all", "since_cursor"],
        help_heading = "Selection options",
        help = help::inline(&rich!(
            "Number of trailing logical lines to display (default from `frontend/server.toml`: `100`)"
        ))
    )]
    pub(crate) lines: Option<usize>,
    /// Display all currently retained log output.
    #[arg(
        short = 'a',
        long,
        conflicts_with_all = ["lines", "since_cursor"],
        help_heading = "Selection options"
    )]
    pub(crate) all: bool,
    /// Read only bytes produced at or after this monotonic byte cursor.
    #[arg(
        long,
        value_name = "SEQ",
        conflicts_with_all = ["lines", "all"],
        help_heading = "Selection options"
    )]
    pub(crate) since_cursor: Option<u64>,
    /// Filter output by Java stream source.
    #[arg(
        long,
        value_enum,
        default_value = "all",
        help_heading = "Selection options"
    )]
    pub(crate) source: LogSource,
}

impl LogsOptions {
    /// Combines parsed log options with a target workspace path into a [`LogsRequest`].
    pub(crate) fn into_request(
        self,
        server: PathBuf,
        expected_domain: Option<HostDomain>,
    ) -> LogsRequest {
        LogsRequest {
            server,
            expected_domain,
            follow: self.follow,
            print_cursor: self.print_cursor,
            lines: self.lines,
            all: self.all,
            since_cursor: self.since_cursor,
            source: self.source.into(),
        }
    }
}

/// CLI `--source` stream filter selector.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum LogSource {
    All,
    Stdout,
    Stderr,
}

impl From<LogSource> for SourceFilter {
    fn from(value: LogSource) -> Self {
        match value {
            LogSource::All => Self::All,
            LogSource::Stdout => Self::Stdout,
            LogSource::Stderr => Self::Stderr,
        }
    }
}

/// Parameters for inspecting or following managed logs.
#[derive(Debug)]
pub(crate) struct LogsRequest {
    pub(crate) server: PathBuf,
    pub(crate) expected_domain: Option<HostDomain>,
    pub(crate) follow: bool,
    pub(crate) print_cursor: bool,
    pub(crate) lines: Option<usize>,
    pub(crate) all: bool,
    pub(crate) since_cursor: Option<u64>,
    pub(crate) source: SourceFilter,
}

/// Executes managed log inspection, tailing, or live follow against the target Host shim.
pub(crate) fn run(request: LogsRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let runtime = Runtime::new()?;
    runtime.block_on(run_async(request, ssh))
}

async fn run_async(request: LogsRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let (executor, server, _) = shim_support::connect(ssh, request.server, "logs").await?;
    let snapshot = shim_support::inspect(&executor, server, request.expected_domain).await?;
    let expected_domain = Some(snapshot.domain());
    let filter = request.source;
    let mut writer = LogsWriter::new();
    let mut cursor = snapshot.logs.latest;
    let mut interrupted = false;

    if let Some(start) = request
        .since_cursor
        .or_else(|| request.all.then_some(snapshot.logs.oldest))
    {
        if !request.follow {
            ensure!(
                start <= snapshot.logs.latest,
                "log cursor is beyond this run's output"
            );
        }
        if !request.follow && start == snapshot.logs.latest {
            cursor = start;
        } else {
            let mut channel = executor
                .call::<SubscribeLogs>(LogsInput {
                    reference: snapshot.reference.clone(),
                    expected_domain,
                    cursor: Some(start),
                    tail: None,
                    max_bytes: MAX_LOG_BLOCK_BYTES,
                    max_items: 32,
                })
                .await?;
            let snapshot_limit = (!request.follow).then_some(snapshot.logs.latest);
            let outcome = drain_channel(
                &mut channel,
                &mut writer,
                filter,
                snapshot_limit,
                &mut cursor,
            )
            .await?;
            interrupted = outcome == DrainOutcome::Interrupted;
        }
    } else {
        let lines = request
            .lines
            .unwrap_or(crate::config::get().server.logs.default_lines);
        if lines == 0 && !request.follow {
            cursor = snapshot.logs.latest;
        } else {
            let mut opened = open_filtered(
                &executor,
                &snapshot.reference,
                expected_domain,
                None,
                &snapshot.logs,
                Some(lines),
                filter,
            )
            .await?;
            if let Some(gap) = &opened.history_gap {
                writer.gap(gap)?;
            }
            emit_history(
                opened.history.drain(..).collect(),
                |source, bytes, finish_after| {
                    writer.push(source, bytes)?;
                    if finish_after {
                        writer.finish_source(source)?;
                    }
                    Ok(())
                },
            )?;
            cursor = opened.history_cursor;

            if request.follow {
                let mut done = false;
                if let Some(batch) = opened.pending {
                    done = emit_batch(&mut writer, batch, filter, None, &mut cursor)?;
                }
                if !done && !opened.finished {
                    let outcome =
                        drain_channel(&mut opened.channel, &mut writer, filter, None, &mut cursor)
                            .await?;
                    interrupted = outcome == DrainOutcome::Interrupted;
                }
            }
        }
    }

    writer.finish_all()?;
    if request.print_cursor {
        writer.cursor(cursor, &snapshot.reference.run_id)?;
    }
    Ok(if interrupted {
        CommandOutcome::Exited(130)
    } else {
        CommandOutcome::Completed
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DrainOutcome {
    Finished,
    Interrupted,
}

async fn drain_channel(
    channel: &mut kacco_exec::operation::StreamingOutput<LogBatch>,
    writer: &mut LogsWriter,
    filter: SourceFilter,
    stop_at: Option<u64>,
    cursor: &mut u64,
) -> Result<DrainOutcome> {
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);
    loop {
        let next = tokio::select! {
            signal = &mut ctrl_c => {
                signal.context("failed to listen for Ctrl+C")?;
                return Ok(DrainOutcome::Interrupted);
            }
            item = channel.next() => item,
        };
        let Some(batch) = next else {
            return Ok(DrainOutcome::Finished);
        };
        let batch = batch?;
        if emit_batch(writer, batch, filter, stop_at, cursor)? {
            return Ok(DrainOutcome::Finished);
        }
    }
}

/// Writes one log batch respecting `filter` and optional snapshot upper bound `stop_at`.
/// Returns `true` when reading should stop.
fn emit_batch(
    writer: &mut LogsWriter,
    batch: LogBatch,
    filter: SourceFilter,
    stop_at: Option<u64>,
    cursor: &mut u64,
) -> Result<bool> {
    if let Some(gap) = &batch.gap
        && stop_at.is_none_or(|limit| gap.from < limit)
    {
        let bounded = match stop_at {
            Some(limit) => Gap {
                from: gap.from,
                to: gap.to.min(limit),
            },
            None => gap.clone(),
        };
        writer.gap(&bounded)?;
    }
    for chunk in batch.batch {
        let limit = match stop_at {
            Some(stop) => stop
                .saturating_sub(chunk.seq)
                .min(chunk.bytes.len() as u64) as usize,
            None => chunk.bytes.len(),
        };
        if limit > 0 && filter.matches(chunk.source) {
            writer.push(chunk.source, &chunk.bytes[..limit])?;
        }
    }
    *cursor = match stop_at {
        Some(stop) => batch.next_cursor.min(stop),
        None => batch.next_cursor,
    };
    if batch.finished || stop_at.is_some_and(|stop| batch.next_cursor >= stop) {
        return Ok(true);
    }
    Ok(false)
}
