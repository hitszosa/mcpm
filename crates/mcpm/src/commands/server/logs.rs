//! Read-only managed server log inspection, tailing, cursor resume, and live follow.

use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum, builder::StyledStr};
use mcpm_backend::operations::server::shim::{
    Gap, LogBatch, LogsInput, MAX_LOG_BLOCK_BYTES, SubscribeLogs,
};
use mcpm_rich::rich;

use super::shim_support::{
    self,
    logs::{SourceFilter, emit_history, open_filtered},
};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    display::server::logs::LogsWriter,
    help::{self, Help},
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Read-only: leaves the server unchanged and never sends commands.
            - Reads the managed log buffer (default `1 MiB` each for stdout and stderr in `backend/shim.toml`), including retained logs from the most recent exited run.
            - Defaults to the last `100` lines (`frontend/server.toml`) and exits; pass `-f`/`--follow` to stream live output until Java exits or `Ctrl+C` (exit code `130`).
            - `--lines 0` skips retained history (combine with `--follow` for live-only streaming, or with `--print-cursor` to read the current cursor).
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            `mcpm logs -n 50`

            `mcpm logs -f --source stderr`

            `mcpm logs --since-cursor 4096 --print-cursor`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary): colored Minecraft log headers on terminal stdout, with Java stderr prefixed by `[[java stderr]]`.
            - [Raw](primary) (`--raw` or redirected stdout): raw log bytes on stdout; retention gaps and `--print-cursor` summaries go to stderr.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct LogsArgs {
    /// Registered server directory or Remote workspace; defaults to the current directory.
    #[arg(short = 's', long, value_name = "PATH", default_value = ".")]
    server: PathBuf,
    /// Follow live log output until Java exits or Ctrl+C is pressed.
    #[arg(short = 'f', long)]
    follow: bool,
    /// Print the final byte cursor and run id to stderr after finishing.
    #[arg(long)]
    print_cursor: bool,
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
    lines: Option<usize>,
    /// Display all currently retained log output.
    #[arg(
        short = 'a',
        long,
        conflicts_with_all = ["lines", "since_cursor"],
        help_heading = "Selection options"
    )]
    all: bool,
    /// Read only bytes produced at or after this monotonic byte cursor.
    #[arg(
        long,
        value_name = "SEQ",
        conflicts_with_all = ["lines", "all"],
        help_heading = "Selection options"
    )]
    since_cursor: Option<u64>,
    /// Filter output by Java stream source.
    #[arg(
        long,
        value_enum,
        default_value = "all",
        help_heading = "Selection options"
    )]
    source: LogSource,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum LogSource {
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

pub(super) fn run(args: LogsArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let runtime = Runtime::new()?;
    runtime.block_on(run_async(args, ssh))
}

async fn run_async(args: LogsArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let (executor, server, _) = shim_support::connect(ssh, args.server, "logs").await?;
    let snapshot = shim_support::inspect(&executor, server).await?;
    let filter: SourceFilter = args.source.into();
    let mut writer = LogsWriter::new();
    let mut cursor = snapshot.logs.latest;
    let mut interrupted = false;

    if let Some(start) = args
        .since_cursor
        .or_else(|| args.all.then_some(snapshot.logs.oldest))
    {
        if !args.follow {
            ensure!(
                start <= snapshot.logs.latest,
                "log cursor is beyond this run's output"
            );
        }
        if !args.follow && start == snapshot.logs.latest {
            cursor = start;
        } else {
            let mut channel = executor
                .call::<SubscribeLogs>(LogsInput {
                    reference: snapshot.reference.clone(),
                    cursor: Some(start),
                    tail: None,
                    max_bytes: MAX_LOG_BLOCK_BYTES,
                    max_items: 32,
                })
                .await?;
            let snapshot_limit = (!args.follow).then_some(snapshot.logs.latest);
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
        let lines = args
            .lines
            .unwrap_or(crate::config::get().server.logs.default_lines);
        if lines == 0 && !args.follow {
            cursor = snapshot.logs.latest;
        } else {
            let mut opened = open_filtered(
                &executor,
                &snapshot.reference,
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

            if args.follow {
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
    if args.print_cursor {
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
    channel: &mut mcpm_exec::operation::StreamingOutput<LogBatch>,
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
