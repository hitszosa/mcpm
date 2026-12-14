//! Per-focus live watch ownership (`ActiveWatch`): subscribes to logs, status, and command
//! results for the currently monitored workspace and aborts cleanly on focus swap.

use std::{
    collections::{HashSet, VecDeque},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use kacco::{
    operations::shim::{
        self, Channel, CommandEvent, CommandPayload, CommandStatus, CommandVisibility,
        CommandsInput, CursorRange, Gap, LogBatch, RuntimeChannel, ShimRef, Snapshot, State,
        StatusInput, SubscribeCommands, SubscribeStatus,
    },
    workspace::HostDomain,
};
use kacco_exec::service::Executor;
use tokio::{
    sync::mpsc,
    task::{JoinHandle, JoinSet},
};

use super::{
    focus::{FocusTarget, LogOpenMode},
    ui::help_page_count,
};
use crate::commands::supports::managed::shim_support::{self, logs as history};

const MAX_HELP_PAGES: usize = 99;

/// Live events emitted exclusively by the currently active [`ActiveWatch`].
pub(super) enum WatchEvent {
    History {
        lines: Vec<history::HistoryLine>,
        history_cursor: u64,
        history_gap: Option<Gap>,
        omitted_lines: usize,
        incremental: bool,
    },
    Logs(LogBatch),
    Status(Snapshot),
    Command(CommandEvent),
    Failed(anyhow::Error),
}

struct Tasks(Vec<JoinHandle<()>>);

impl Drop for Tasks {
    fn drop(&mut self) {
        for task in &self.0 {
            task.abort();
        }
    }
}

/// Exclusive owner of live log/status/command subscriptions and console command queue for one
/// monitored workspace focus.
///
/// Dropping an [`ActiveWatch`] immediately aborts all background stream tasks and discards any
/// unread buffered events, preventing stale output from leaking across `@switch`.
pub(super) struct ActiveWatch {
    pub(super) id: u64,
    pub(super) focus: FocusTarget,
    pub(super) reference: ShimRef,
    pub(super) domain: HostDomain,
    pub(super) state: State,
    pub(super) channel: RuntimeChannel,
    pub(super) events: mpsc::Receiver<WatchEvent>,
    _tasks: Tasks,
    pub(super) pending_commands: VecDeque<CommandPayload>,
    pub(super) help: JoinSet<Option<Vec<String>>>,
    pub(super) help_requested: bool,
    pub(super) submitted: HashSet<String>,
    pub(super) last_restarting_attempt: Option<u32>,
    pub(super) exit_reported_for_generation: bool,
    pub(super) logs_finished: bool,
    pub(super) commands_finished: bool,
}

impl ActiveWatch {
    /// Establishes live status, command, and log subscriptions for `reference` before returning.
    ///
    /// If any handshake fails, no existing watch is disturbed and the error is returned cleanly.
    pub(super) async fn open(
        id: u64,
        executor: &Executor,
        focus: FocusTarget,
        reference: ShimRef,
        domain: HostDomain,
        log_mode: LogOpenMode,
    ) -> Result<(Self, Snapshot)> {
        let expected_domain = Some(domain);
        let status_input = StatusInput {
            reference: reference.clone(),
            expected_domain,
            interval_ms: None,
        };
        let status_timeout = status_input.timeout();
        let mut status_channel = tokio::time::timeout(
            status_timeout,
            executor.call::<SubscribeStatus>(status_input),
        )
        .await
        .context("state Channel handshake timed out; Java's exit is not confirmed")??;
        let initial_snapshot = tokio::time::timeout(status_timeout, status_channel.next())
            .await
            .context("initial state Channel snapshot timed out; Java's exit is not confirmed")?
            .context("state Channel closed without an initial snapshot")??;

        let mut result_channel = tokio::time::timeout(
            status_timeout,
            executor.call::<SubscribeCommands>(CommandsInput {
                reference: reference.clone(),
                expected_domain,
            }),
        )
        .await
        .context("command result subscription timed out")??;
        ensure!(
            matches!(
                tokio::time::timeout(status_timeout, result_channel.next())
                    .await
                    .context("command result subscription handshake timed out")?
                    .context("command result Channel closed before Ready")??,
                CommandEvent::Ready
            ),
            "command result Channel did not establish a live subscription"
        );

        let initially_exited = initial_snapshot.state.is_exited();
        let initial_logs = initial_snapshot.logs.clone();
        let (updates, events) = mpsc::channel(8);
        let tasks = Tasks(vec![
            tokio::spawn({
                let executor = executor.clone();
                let reference = reference.clone();
                let updates = updates.clone();
                async move {
                    let result = follow_logs(
                        &executor,
                        &reference,
                        expected_domain,
                        log_mode,
                        initial_logs,
                        &updates,
                    )
                    .await;
                    if let Err(error) = result {
                        let _ = updates.send(WatchEvent::Failed(error)).await;
                    }
                }
            }),
            tokio::spawn({
                let updates = updates.clone();
                async move {
                    if let Err(error) =
                        follow_status(status_channel, status_timeout, initially_exited, &updates)
                            .await
                    {
                        let _ = updates.send(WatchEvent::Failed(error)).await;
                    }
                }
            }),
            tokio::spawn({
                let updates = updates.clone();
                async move {
                    let result = async {
                        while let Some(event) = result_channel.next().await {
                            let event = event?;
                            let done = matches!(event, CommandEvent::Done);
                            updates.send(WatchEvent::Command(event)).await?;
                            if done {
                                return Ok::<_, anyhow::Error>(());
                            }
                        }
                        anyhow::bail!("command result Channel closed before Done")
                    }
                    .await;
                    if let Err(error) = result {
                        let _ = updates.send(WatchEvent::Failed(error)).await;
                    }
                }
            }),
        ]);
        drop(updates);

        let watch = Self {
            id,
            focus,
            reference,
            domain,
            state: initial_snapshot.state.clone(),
            channel: initial_snapshot.channel,
            events,
            _tasks: tasks,
            pending_commands: VecDeque::new(),
            help: JoinSet::new(),
            help_requested: false,
            submitted: HashSet::new(),
            last_restarting_attempt: None,
            exit_reported_for_generation: false,
            logs_finished: false,
            commands_finished: false,
        };
        Ok((watch, initial_snapshot))
    }

    pub(super) fn spawn_help_fetch(&mut self, executor: &Executor, listener_id: &str) {
        self.help_requested = true;
        let executor = executor.clone();
        let reference = self.reference.clone();
        let expected_domain = Some(self.domain);
        let listener_id = listener_id.to_owned();
        self.help.spawn(async move {
            fetch_help_pages(&executor, &reference, expected_domain, &listener_id).await
        });
    }
}

async fn follow_logs(
    executor: &Executor,
    reference: &ShimRef,
    expected_domain: Option<HostDomain>,
    mode: LogOpenMode,
    range: CursorRange,
    updates: &mpsc::Sender<WatchEvent>,
) -> Result<()> {
    let (cursor, lines, incremental) = match mode {
        LogOpenMode::FromCursor(cursor) => (Some(cursor), None, false),
        LogOpenMode::FirstVisit { history_lines } => (None, Some(history_lines), false),
        LogOpenMode::Resume {
            since_cursor,
            history_lines,
        } => {
            if history_lines == 0 {
                (Some(range.latest), Some(0), true)
            } else if since_cursor >= range.latest {
                (Some(since_cursor), None, true)
            } else {
                (Some(since_cursor), Some(history_lines), true)
            }
        }
    };

    let mut opened = history::open(executor, reference, expected_domain, cursor, &range, lines).await?;
    if lines.is_some_and(|limit| limit > 0) {
        updates
            .send(WatchEvent::History {
                lines: opened.history.drain(..).collect(),
                history_cursor: opened.history_cursor,
                history_gap: opened.history_gap,
                omitted_lines: opened.omitted_history_lines,
                incremental,
            })
            .await?;
    }
    if let Some(batch) = opened.pending
        && (!batch.batch.is_empty() || batch.gap.is_some() || batch.finished)
    {
        updates.send(WatchEvent::Logs(batch)).await?;
    }
    while let Some(batch) = opened.channel.next().await {
        updates.send(WatchEvent::Logs(batch?)).await?;
    }
    Ok(())
}

async fn follow_status(
    mut channel: kacco_exec::operation::StreamingOutput<Snapshot>,
    timeout: Duration,
    mut exited: bool,
    updates: &mpsc::Sender<WatchEvent>,
) -> Result<()> {
    loop {
        match tokio::time::timeout(timeout, channel.next())
            .await
            .context("state Channel heartbeat timed out; Java's exit is not confirmed")?
        {
            Some(snapshot) => {
                let snapshot = snapshot?;
                exited = snapshot.state.is_exited();
                updates.send(WatchEvent::Status(snapshot)).await?;
            }
            None => {
                ensure!(
                    exited,
                    "state Channel disconnected without a final Java exit snapshot"
                );
                return Ok(());
            }
        }
    }
}

async fn fetch_help_pages(
    executor: &Executor,
    reference: &ShimRef,
    expected_domain: Option<HostDomain>,
    listener_id: &str,
) -> Option<Vec<String>> {
    let first = send_help_page(executor, reference, expected_domain, listener_id, "help".into()).await?;
    let last_page = help_page_count(&first).unwrap_or(1).min(MAX_HELP_PAGES);
    let mut pages = Vec::with_capacity(last_page);
    pages.push(first);
    for page in 2..=last_page {
        match send_help_page(
            executor,
            reference,
            expected_domain,
            listener_id,
            format!("help {page}"),
        )
        .await
        {
            Some(output) if !output.trim().is_empty() => pages.push(output),
            _ => break,
        }
    }
    Some(pages)
}

async fn send_help_page(
    executor: &Executor,
    reference: &ShimRef,
    expected_domain: Option<HostDomain>,
    listener_id: &str,
    command: String,
) -> Option<String> {
    let result = shim_support::send_command(
        executor,
        reference,
        expected_domain,
        listener_id,
        uuid::Uuid::new_v4().to_string(),
        CommandPayload::Literal(command),
        CommandVisibility::Internal,
    )
    .await
    .ok()?;
    (result.status == CommandStatus::Accepted
        && result.result == shim::CommandOutcome::Completed
        && result.channel == Channel::Rcon)
        .then_some(result.output)
        .flatten()
}
