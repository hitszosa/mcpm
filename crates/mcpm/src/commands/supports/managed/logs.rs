//! Shared managed log inspection, tailing, cursor resume, and live follow execution flow.

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use kacco::{
    operations::shim::{Gap, LogBatch, LogsInput, MAX_LOG_BLOCK_BYTES, Source, SubscribeLogs},
    workspace::HostDomain,
};
use kacco_rich::rich;

use super::shim_support::{
    self,
    logs::{emit_history, open_filtered},
};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    help,
    output::{
        self, OutputFormat, StableLabel, ToJson,
        shared::managed::logs::{
            self as logs_output, LogLineFramer, LogsConsoleWriter, SourceFilter,
            json::{LogEntry, LogGapRange, LogsEvent},
        },
    },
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
    let format = output::resolve("logs", logs_output::MODE)?;
    let runtime = Runtime::new()?;
    runtime.block_on(run_async(request, format, ssh))
}

enum LogsSink {
    Console(LogsConsoleWriter),
    JsonSnapshot {
        framer: LogLineFramer,
        gaps: Vec<LogGapRange>,
        entries: Vec<LogEntry>,
    },
    JsonFollow {
        framer: LogLineFramer,
    },
}

impl LogsSink {
    fn new(format: OutputFormat, follow: bool, run_id: String) -> Self {
        match format {
            OutputFormat::Console => Self::Console(LogsConsoleWriter::new(run_id)),
            OutputFormat::Json if follow => Self::JsonFollow {
                framer: LogLineFramer::default(),
            },
            OutputFormat::Json => Self::JsonSnapshot {
                framer: LogLineFramer::default(),
                gaps: Vec::new(),
                entries: Vec::new(),
            },
            OutputFormat::Tsv | OutputFormat::Tui => {
                unreachable!("logs does not support {format:?}")
            }
        }
    }

    fn push(&mut self, source: Source, seq: u64, bytes: &[u8]) -> Result<()> {
        match self {
            Self::Console(writer) => writer.push(source, bytes),
            Self::JsonSnapshot {
                framer, entries, ..
            } => framer.push(source, seq, bytes, &mut |entry| {
                entries.push(entry);
                Ok(())
            }),
            Self::JsonFollow { framer } => framer.push(source, seq, bytes, &mut write_follow_log),
        }
    }

    fn finish_source(&mut self, source: Source) -> Result<()> {
        match self {
            Self::Console(writer) => writer.finish_source(source),
            Self::JsonSnapshot {
                framer, entries, ..
            } => framer.finish_source(source, &mut |entry| {
                entries.push(entry);
                Ok(())
            }),
            Self::JsonFollow { framer } => framer.finish_source(source, &mut write_follow_log),
        }
    }

    fn gap(&mut self, gap: &Gap) -> Result<()> {
        match self {
            Self::Console(writer) => writer.gap(gap),
            Self::JsonSnapshot {
                framer,
                gaps,
                entries,
            } => {
                framer.finish_all(&mut |entry| {
                    entries.push(entry);
                    Ok(())
                })?;
                gaps.push(gap.to_json());
                Ok(())
            }
            Self::JsonFollow { framer } => {
                framer.finish_all(&mut write_follow_log)?;
                let mut stdout = io::stdout().lock();
                output::json::write_event(&mut stdout, &LogsEvent::Gap(gap.to_json()))?;
                Ok(())
            }
        }
    }
}

fn write_follow_log(entry: LogEntry) -> Result<()> {
    let mut stdout = io::stdout().lock();
    output::json::write_event(&mut stdout, &LogsEvent::Log(entry))?;
    Ok(())
}

async fn run_async(
    request: LogsRequest,
    format: OutputFormat,
    ssh: SshArgs,
) -> Result<CommandOutcome> {
    let (executor, server, _) = shim_support::connect(ssh, request.server).await?;
    let snapshot = shim_support::inspect(&executor, server, request.expected_domain).await?;
    let domain = snapshot.domain();
    let expected_domain = Some(domain);
    let filter = request.source;
    let mut sink = LogsSink::new(format, request.follow, snapshot.reference.run_id.clone());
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
                &mut sink,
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
                sink.gap(gap)?;
            }
            emit_history(
                opened.history.drain(..).collect(),
                |line, finish_after| {
                    sink.push(line.source, line.cursor_start, &line.bytes)?;
                    if finish_after {
                        sink.finish_source(line.source)?;
                    }
                    Ok(())
                },
            )?;
            cursor = opened.history_cursor;

            if request.follow {
                let mut done = false;
                if let Some(batch) = opened.pending {
                    done = emit_batch(&mut sink, batch, filter, None, &mut cursor)?;
                }
                if !done && !opened.finished {
                    let outcome =
                        drain_channel(&mut opened.channel, &mut sink, filter, None, &mut cursor)
                            .await?;
                    interrupted = outcome == DrainOutcome::Interrupted;
                }
            }
        }
    }

    match sink {
        LogsSink::Console(mut writer) => {
            writer.finish_all()?;
            if request.print_cursor {
                writer.cursor(cursor)?;
            }
        }
        LogsSink::JsonSnapshot {
            mut framer,
            gaps,
            mut entries,
        } => {
            framer.finish_all(&mut |entry| {
                entries.push(entry);
                Ok(())
            })?;
            let out = logs_output::Output {
                run_id: &snapshot.reference.run_id,
                domain,
                server: &snapshot.reference.server,
                source_filter: filter,
                oldest_cursor: snapshot.logs.oldest,
                latest_cursor: snapshot.logs.latest,
                cursor,
                gaps,
                entries,
            };
            let mut stdout = io::stdout().lock();
            output::json::write_value(&mut stdout, &out)?;
            stdout.flush()?;
        }
        LogsSink::JsonFollow { mut framer } => {
            framer.finish_all(&mut write_follow_log)?;
            let mut stdout = io::stdout().lock();
            output::json::write_event(
                &mut stdout,
                &LogsEvent::End {
                    run_id: snapshot.reference.run_id.clone(),
                    domain: domain.stable_label().to_owned(),
                    cursor,
                    finished: !interrupted,
                    interrupted,
                },
            )?;
        }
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
    sink: &mut LogsSink,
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
        if emit_batch(sink, batch, filter, stop_at, cursor)? {
            return Ok(DrainOutcome::Finished);
        }
    }
}

/// Writes one log batch respecting `filter` and optional snapshot upper bound `stop_at`.
/// Returns `true` when reading should stop.
fn emit_batch(
    sink: &mut LogsSink,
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
        sink.gap(&bounded)?;
    }
    for chunk in batch.batch {
        let limit = match stop_at {
            Some(stop) => stop
                .saturating_sub(chunk.seq)
                .min(chunk.bytes.len() as u64) as usize,
            None => chunk.bytes.len(),
        };
        if limit > 0 && filter.matches(chunk.source) {
            sink.push(chunk.source, chunk.seq, &chunk.bytes[..limit])?;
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
