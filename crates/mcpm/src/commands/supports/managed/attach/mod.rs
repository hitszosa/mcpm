//! Shared Local/Remote attach session loop: anchors a Server or Velocity cluster Root while
//! allowing live focus switching (`@switch`), cluster subserver control, and automatic exit
//! fallback (`Child -> Root -> first open Child -> exit`).

use std::{
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
use kacco::{
    operations::{
        shim::{
            CommandEvent, CommandPayload, CommandResult, CommandStatus, CommandVisibility,
            ExitReason, FullStatusOutput, KillResult, RconStatus, ShimRef, Snapshot, Source, State,
        },
        status::StatusQueryOutput,
    },
    workspace::HostDomain,
};
use kacco_exec::service::Executor;
use tokio::{
    sync::{Notify, mpsc},
    task::{JoinHandle, JoinSet},
};

use super::{
    shim_support::{self, logs as history},
    status::DEFAULT_DYNAMIC_INTERVAL,
};
use crate::{
    commands::{CommandOutcome as Exit, execution::Runtime},
    display::{
        attach::{Display, SendDecision},
        workspace::format_exit,
    },
    server::RemoteInfo,
    ssh::SshArgs,
};

mod builtin;
mod command_history;
pub(crate) mod focus;
mod input;
mod ops;
mod watch;

use builtin::TargetArg;
use focus::{FocusTarget, LogOpenMode, SeenCursors};
use input::Input;
use ops::{FocusAction, OpOutcome, TargetedAction};
use watch::{ActiveWatch, WatchEvent};

/// Parameters for attaching to an existing managed Java instance (or `@route...` cluster child).
#[derive(Debug)]
pub(crate) struct AttachRequest {
    pub(crate) server: PathBuf,
    pub(crate) expected_domain: Option<HostDomain>,
    pub(crate) history_lines: Option<usize>,
    pub(crate) no_ui: bool,
    pub(crate) input_height: u16,
}

/// Connects to an existing managed instance or cluster and enters the interactive/console/raw
/// attach loop.
pub(crate) fn run(request: AttachRequest, ssh: SshArgs) -> Result<Exit> {
    let runtime = Runtime::new()?;
    runtime.block_on(async move {
        let resolved = ssh.connect_workspace(request.server).await?;
        let history_lines = request.history_lines.unwrap_or_else(default_history_lines);

        if let Some(selection) = resolved.cluster_selection {
            if request.expected_domain == Some(HostDomain::Server)
                && selection.target_domain != HostDomain::Server
            {
                bail!(
                    "@{} is a Velocity Node, not a Minecraft Server; use `mcpm node attach @{}`",
                    selection.route_path.join("/"),
                    selection.route_path.join("/")
                );
            }
            let route_label = selection.route_path.join("/");
            let status = shim_support::full_status(
                &resolved.executor,
                resolved.path.clone(),
                Some(selection.target_domain),
            )
            .await?;
            let FullStatusOutput::Managed(full) = status else {
                bail!("@{route_label} is not running; use `launch @{route_label}` to start it");
            };
            if let State::Exited { reason } = &full.snapshot.state {
                bail!(
                    "@{route_label} has exited ({}); use `launch @{route_label}` to start a new instance",
                    format_exit(reason)
                );
            }
            return flow_session(SessionStart {
                executor: resolved.executor,
                root_path: selection.root,
                root_domain: HostDomain::Node,
                root_remote: selection.root_remote,
                initial_focus: FocusTarget::Child {
                    route_path: selection.route_path,
                    server: resolved.path,
                    domain: selection.target_domain,
                },
                initial_ref: full.snapshot.reference,
                initial_log_mode: LogOpenMode::FirstVisit { history_lines },
                session_history_lines: history_lines,
                initial_cluster_status: None,
                no_ui: request.no_ui,
                input_height: request.input_height,
            })
            .await;
        }

        let status = shim_support::status_query(
            &resolved.executor,
            resolved.path.clone(),
            request.expected_domain,
            false,
        )
        .await?;
        let root_domain = match &status {
            StatusQueryOutput::Single(single) => single.domain(),
            StatusQueryOutput::Cluster(_) => HostDomain::Node,
        };
        let Some(selected) = focus::select_next_focus(&status, &[]) else {
            let root = match &status {
                StatusQueryOutput::Single(single) => single,
                StatusQueryOutput::Cluster(cluster) => &cluster.root,
            };
            match root {
                FullStatusOutput::Managed(full) => {
                    if let State::Exited { reason } = &full.snapshot.state {
                        bail!(
                            "Java has exited ({}); use launch to start a new instance",
                            format_exit(reason)
                        );
                    }
                    bail!("no active server or node is running; use launch to start a new instance");
                }
                FullStatusOutput::NoManagedRun { server, .. } => {
                    bail!(
                        "no managed run found for {}; use launch to start a new instance",
                        server.display()
                    );
                }
            }
        };

        flow_session(SessionStart {
            executor: resolved.executor,
            root_path: resolved.path,
            root_domain,
            root_remote: resolved.remote,
            initial_focus: selected.target,
            initial_ref: selected.reference,
            initial_log_mode: LogOpenMode::FirstVisit { history_lines },
            session_history_lines: history_lines,
            initial_cluster_status: (root_domain == HostDomain::Node).then_some(status),
            no_ui: request.no_ui,
            input_height: request.input_height,
        })
        .await
    })
}

/// Runs the live attachment loop for a directly launched Server or Root Velocity Node.
#[expect(
    clippy::too_many_arguments,
    reason = "Direct connected handoff from managed launch"
)]
pub(crate) async fn flow(
    executor: Executor,
    reference: ShimRef,
    remote: Option<RemoteInfo>,
    expected_domain: Option<HostDomain>,
    cursor: Option<u64>,
    history_lines: Option<usize>,
    no_ui: bool,
    input_height: u16,
) -> Result<Exit> {
    let root_domain = match expected_domain {
        Some(domain) => domain,
        None => {
            shim_support::inspect(&executor, reference.server.clone(), None)
                .await?
                .domain()
        }
    };
    let session_history_lines = history_lines.unwrap_or_else(default_history_lines);
    let initial_log_mode = match cursor {
        Some(c) => LogOpenMode::FromCursor(c),
        None => LogOpenMode::FirstVisit {
            history_lines: session_history_lines,
        },
    };
    flow_session(SessionStart {
        executor,
        root_path: reference.server.clone(),
        root_domain,
        root_remote: remote,
        initial_focus: FocusTarget::Root,
        initial_ref: reference,
        initial_log_mode,
        session_history_lines,
        initial_cluster_status: None,
        no_ui,
        input_height,
    })
    .await
}

/// Runs a global cluster `attach` session anchored at `root_path` and pre-focused on a newly
/// launched child (`launch @route...` without `--detach`).
#[expect(
    clippy::too_many_arguments,
    reason = "Direct connected handoff from cluster child launch"
)]
pub(crate) async fn flow_cluster(
    executor: Executor,
    root_path: PathBuf,
    root_remote: Option<RemoteInfo>,
    route_path: Vec<String>,
    launched_ref: ShimRef,
    target_domain: HostDomain,
    initial_cursor: u64,
    no_ui: bool,
    input_height: u16,
) -> Result<Exit> {
    flow_session(SessionStart {
        executor,
        root_path,
        root_domain: HostDomain::Node,
        root_remote,
        initial_focus: FocusTarget::Child {
            route_path,
            server: launched_ref.server.clone(),
            domain: target_domain,
        },
        initial_ref: launched_ref,
        initial_log_mode: LogOpenMode::FromCursor(initial_cursor),
        session_history_lines: default_history_lines(),
        initial_cluster_status: None,
        no_ui,
        input_height,
    })
    .await
}

/// Transitions from `status -d` (`a` key) into a global cluster `attach` session using the shared
/// [`focus::select_next_focus`] rule.
pub(crate) async fn flow_from_cluster_status(
    executor: Executor,
    root_path: PathBuf,
    root_remote: Option<RemoteInfo>,
    initial_status: StatusQueryOutput,
    history_lines: usize,
    no_ui: bool,
    input_height: u16,
) -> Result<Exit> {
    let selected = focus::select_next_focus(&initial_status, &[])
        .context("no active server or node is available to attach")?;
    flow_session(SessionStart {
        executor,
        root_path,
        root_domain: HostDomain::Node,
        root_remote,
        initial_focus: selected.target,
        initial_ref: selected.reference,
        initial_log_mode: LogOpenMode::FirstVisit { history_lines },
        session_history_lines: history_lines,
        initial_cluster_status: Some(initial_status),
        no_ui,
        input_height,
    })
    .await
}

struct SessionStart {
    executor: Executor,
    root_path: PathBuf,
    root_domain: HostDomain,
    root_remote: Option<RemoteInfo>,
    initial_focus: FocusTarget,
    initial_ref: ShimRef,
    initial_log_mode: LogOpenMode,
    session_history_lines: usize,
    initial_cluster_status: Option<StatusQueryOutput>,
    no_ui: bool,
    input_height: u16,
}

#[derive(Clone)]
enum PollerFocus {
    Root,
    Child { server: PathBuf, domain: HostDomain },
}

impl PollerFocus {
    fn from_target(target: &FocusTarget) -> Self {
        match target {
            FocusTarget::Root => Self::Root,
            FocusTarget::Child { server, domain, .. } => Self::Child {
                server: server.clone(),
                domain: *domain,
            },
        }
    }
}

struct PolledClusterStatus {
    root: StatusQueryOutput,
    focused: Option<FullStatusOutput>,
    focus_server: Option<PathBuf>,
}

struct PollerGuard {
    handle: Option<JoinHandle<()>>,
}

impl Drop for PollerGuard {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.abort();
        }
    }
}

struct PendingSwitch {
    seq: u64,
    target: Option<FocusTarget>,
    handle: JoinHandle<OpOutcome>,
}

impl PendingSwitch {
    fn abort(self) {
        self.handle.abort();
    }
}

fn default_history_lines() -> usize {
    crossterm::terminal::size().map_or(24, |(_, height)| height as usize)
}

async fn flow_session(start: SessionStart) -> Result<Exit> {
    let SessionStart {
        executor,
        root_path,
        root_domain,
        root_remote,
        initial_focus,
        initial_ref,
        initial_log_mode,
        session_history_lines,
        initial_cluster_status,
        no_ui,
        input_height,
    } = start;

    let is_cluster_session = root_domain == HostDomain::Node;
    let mut next_watch_id: u64 = 1;
    let initial_domain = initial_focus.domain(root_domain);
    let (mut active, initial_snapshot) = ActiveWatch::open(
        next_watch_id,
        &executor,
        initial_focus,
        initial_ref,
        initial_domain,
        initial_log_mode,
    )
    .await?;
    next_watch_id += 1;

    let mut seen_cursors = SeenCursors::default();
    match initial_log_mode {
        LogOpenMode::FromCursor(cursor) => seen_cursors.record_seen(&active.reference, cursor),
        LogOpenMode::FirstVisit { history_lines: 0 } => {
            seen_cursors.record_seen(&active.reference, initial_snapshot.logs.latest);
        }
        LogOpenMode::FirstVisit { .. } | LogOpenMode::Resume { .. } => {}
    }

    let mut display = Display::new(
        no_ui,
        input_height,
        initial_snapshot.state.clone(),
        initial_snapshot.channel,
        root_remote,
        executor.traffic_stats(),
    )?;
    display.builtin_hints(builtin::hints(root_domain));
    let mut latest_cluster_status = if is_cluster_session {
        display.set_focus(
            initial_snapshot.state.clone(),
            initial_snapshot.channel,
            active.focus.route_path().map(<[String]>::to_vec),
            true,
        )?;
        if let Some(status) = initial_cluster_status {
            display.set_cluster_status(status.clone(), None);
            Some(status)
        } else {
            None
        }
    } else {
        None
    };

    let mut reader = input::Reader::new(display.is_tui())?;
    let mut diagnostics_open = display.is_tui();
    #[cfg(unix)]
    let mut interrupts =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    #[cfg(windows)]
    let mut interrupts = tokio::signal::windows::ctrl_c()?;
    let listener_id = uuid::Uuid::new_v4().to_string();

    // Session-level background cluster poller (TUI Node sessions only).
    let poller_focus = Arc::new(RwLock::new(PollerFocus::from_target(&active.focus)));
    let poller_refresh = Arc::new(Notify::new());
    let (poller_tx, mut poller_rx) = mpsc::channel::<PolledClusterStatus>(4);
    let mut poller_open = is_cluster_session && display.is_tui();
    let _poller_guard = if poller_open {
        let executor = executor.clone();
        let root_path = root_path.clone();
        let focus = Arc::clone(&poller_focus);
        let refresh = Arc::clone(&poller_refresh);
        Some(PollerGuard {
            handle: Some(tokio::spawn(async move {
                follow_cluster_status(
                    &executor,
                    root_path,
                    focus,
                    refresh,
                    DEFAULT_DYNAMIC_INTERVAL,
                    &poller_tx,
                )
                .await;
            })),
        })
    } else {
        drop(poller_tx);
        None
    };

    // Session-level RPC tracking: survives focus swaps so in-flight mutating RPCs finish cleanly;
    // read-only `@status` queries live in `status_ops` so they abort immediately on `@detach`.
    let mut commands: JoinSet<(u64, String, Result<CommandResult>)> = JoinSet::new();
    let mut actions: JoinSet<(u64, String, Result<FocusAction>)> = JoinSet::new();
    let mut ops: JoinSet<OpOutcome> = JoinSet::new();
    let mut status_ops: JoinSet<OpOutcome> = JoinSet::new();
    let mut pending_switch: Option<PendingSwitch> = None;
    let mut next_switch_seq: u64 = 1;
    let mut command_history = command_history::CommandHistory::default();
    let mut detaching = false;

    let mut redraw = tokio::time::interval(Duration::from_millis(100));
    redraw.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut restart_redraw = tokio::time::interval(Duration::from_millis(50));
    restart_redraw.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    {
        sync_terminal_size(&mut display, &reader)?;
        if !active.focus.is_root() {
            display.switch_divider(&active.focus.label())?;
        }
        sync_initial_restarting_state(&mut display, &mut active, &initial_snapshot.state)?;
        display.draw(executor.traffic_stats())?;
    }

    loop {
        if active.domain == HostDomain::Server
            && !active.help_requested
            && !detaching
            && display.is_tui()
            && display.state.rcon_status() == Some(RconStatus::Connected)
        {
            active.spawn_help_fetch(&executor, &listener_id);
        }

        if commands.is_empty()
            && let Some(payload) = active.pending_commands.pop_front()
        {
            let watch_id = active.id;
            let executor = executor.clone();
            let reference = active.reference.clone();
            let expected_domain = Some(active.domain);
            let listener_id = listener_id.clone();
            let id = uuid::Uuid::new_v4().to_string();
            active.submitted.insert(id.clone());
            commands.spawn(async move {
                let result = shim_support::send_command(
                    &executor,
                    &reference,
                    expected_domain,
                    &listener_id,
                    id.clone(),
                    payload,
                    CommandVisibility::User,
                )
                .await;
                (watch_id, id, result)
            });
        }

        if detaching {
            active.help.abort_all();
            status_ops.abort_all();
            if let Some(switch) = pending_switch.take() {
                switch.abort();
            }
        }
        if detaching
            && actions.is_empty()
            && commands.is_empty()
            && ops.is_empty()
            && status_ops.is_empty()
            && active.pending_commands.is_empty()
            && active.help.is_empty()
            && active.submitted.is_empty()
        {
            return Ok(Exit::Completed);
        }

        if active.logs_finished
            && active.commands_finished
            && let Some(exit) = display.state.exit_reason().cloned()
        {
            sync_terminal_size(&mut display, &reader)?;
            if let Some(outcome) = handle_active_watch_exit(
                &exit,
                detaching,
                is_cluster_session,
                &executor,
                &root_path,
                &seen_cursors,
                session_history_lines,
                &mut next_watch_id,
                &mut active,
                &mut pending_switch,
                &mut latest_cluster_status,
                &mut display,
                &poller_focus,
                &poller_refresh,
            )
            .await?
            {
                return Ok(outcome);
            }
            display.draw(executor.traffic_stats())?;
            continue;
        }

        tokio::select! {
            _ = redraw.tick() => {
                display.expire_confirmation();
            },
            _ = restart_redraw.tick(), if matches!(display.state, State::Restarting { .. }) => {},
            diagnostic = display.diagnostics.recv(), if diagnostics_open => {
                sync_terminal_size(&mut display, &reader)?;
                match diagnostic {
                    Some((bytes, dropped)) => display.diagnostic(&bytes, dropped)?,
                    None => diagnostics_open = false,
                }
            }
            signal = interrupts.recv() => {
                ensure!(signal.is_some(), "interrupt notification stream ended");
                spawn_focus_interrupt(
                    &mut actions,
                    &mut active,
                    executor.clone(),
                    listener_id.clone(),
                );
            }
            polled = poller_rx.recv(), if poller_open => {
                match polled {
                    Some(polled) => {
                        let matches_active = match (&active.focus, &polled.focus_server) {
                            (FocusTarget::Root, None) => true,
                            (FocusTarget::Child { server, .. }, Some(polled_server)) => {
                                server == polled_server
                            }
                            _ => false,
                        };
                        let focused = if matches_active { polled.focused } else { None };
                        latest_cluster_status = Some(polled.root.clone());
                        display.set_cluster_status(polled.root, focused);
                    }
                    None => poller_open = false,
                }
            }
            result = active.help.join_next(), if !active.help.is_empty() => {
                match result.context("help task disappeared")? {
                    Ok(pages) => display.help_result(pages.as_deref()),
                    Err(error) if error.is_cancelled() => {}
                    Err(_) => display.help_result(None),
                }
            }
            command = commands.join_next(), if !commands.is_empty() => {
                sync_terminal_size(&mut display, &reader)?;
                match command.context("console command disappeared")? {
                    Ok((watch_id, id, Ok(result))) => {
                        if watch_id == active.id && result.status != CommandStatus::Accepted {
                            active.submitted.remove(&id);
                            display.notice(
                                "command",
                                result.diagnostic.as_deref().unwrap_or("Java has exited"),
                            )?;
                        }
                    }
                    Ok((watch_id, id, Err(error))) => {
                        if watch_id == active.id {
                            active.submitted.remove(&id);
                        }
                        display.error("command", &error)?;
                    }
                    Err(error) => {
                        return Err(error)
                            .context("console command task failed; Java was not stopped automatically");
                    }
                }
            }
            action = actions.join_next(), if !actions.is_empty() => {
                sync_terminal_size(&mut display, &reader)?;
                match action.context("control action disappeared")? {
                    Ok((watch_id, id, Ok(FocusAction::Command(result)))) => {
                        if watch_id == active.id && result.status != CommandStatus::Accepted {
                            active.submitted.remove(&id);
                            display.notice(
                                "command",
                                result.diagnostic.as_deref().unwrap_or("Java has exited"),
                            )?;
                        }
                    }
                    Ok((watch_id, id, Ok(FocusAction::Kill(result)))) => {
                        if watch_id == active.id && result == KillResult::AlreadyExited {
                            active.submitted.remove(&id);
                            display.notice("kill", "Java has exited")?;
                        }
                    }
                    Ok((watch_id, id, Err(error))) => {
                        if watch_id == active.id {
                            active.submitted.remove(&id);
                        }
                        display.error("control", &error)?;
                    }
                    Err(error) => {
                        return Err(error)
                            .context("attach control task failed; Java was not stopped automatically");
                    }
                }
            }
            op = ops.join_next(), if !ops.is_empty() => {
                sync_terminal_size(&mut display, &reader)?;
                let outcome = op
                    .context("attach background operation disappeared")?
                    .context("attach background operation panicked")?;
                handle_op_outcome(
                    outcome,
                    &mut display,
                    &mut active,
                    &commands,
                    &mut actions,
                    &mut seen_cursors,
                    &executor,
                    &listener_id,
                    &poller_refresh,
                )?;
            }
            op = status_ops.join_next(), if !status_ops.is_empty() => {
                sync_terminal_size(&mut display, &reader)?;
                match op.context("status query task disappeared")? {
                    Ok(outcome) => handle_op_outcome(
                        outcome,
                        &mut display,
                        &mut active,
                        &commands,
                        &mut actions,
                        &mut seen_cursors,
                        &executor,
                        &listener_id,
                        &poller_refresh,
                    )?,
                    Err(error) if error.is_cancelled() => {}
                    Err(error) => display.error("status", &anyhow::Error::from(error))?,
                }
            }
            switch_res = async {
                (&mut pending_switch
                    .as_mut()
                    .expect("guarded by is_some")
                    .handle)
                    .await
            }, if pending_switch.is_some() => {
                let expected_seq = pending_switch.take().expect("guarded by is_some").seq;
                sync_terminal_size(&mut display, &reader)?;
                match switch_res {
                    Ok(OpOutcome::Switch { seq, result }) if seq == expected_seq => match result {
                        Ok(ready) => {
                            apply_focus_swap(
                                &mut active,
                                ready.watch,
                                ready.initial_snapshot,
                                &mut display,
                                &poller_focus,
                                &poller_refresh,
                            )?;
                        }
                        Err(error) => display.error("switch", &error)?,
                    },
                    Ok(_) => {}
                    Err(error) if error.is_cancelled() => {}
                    Err(error) => {
                        display.error("switch", &anyhow::Error::from(error))?;
                    }
                }
            }
            event = active.events.recv() => {
                sync_terminal_size(&mut display, &reader)?;
                match event {
                    Some(WatchEvent::History {
                        lines,
                        history_cursor,
                        history_gap,
                        omitted_lines,
                        incremental,
                    }) => {
                        seen_cursors.record_seen(&active.reference, history_cursor);
                        if let Some(gap) = history_gap {
                            display.notice(
                                "logs",
                                &format!("output gap {}..{} (retention exceeded)", gap.from, gap.to),
                            )?;
                        }
                        if incremental && omitted_lines > 0 {
                            display.notice(
                                "logs",
                                &format!("{omitted_lines} unseen lines omitted while unfocused"),
                            )?;
                        }
                        if !lines.is_empty() {
                            if !incremental {
                                display.history_divider()?;
                            }
                            history::emit_history(lines, |source, bytes, finish_after| {
                                display.logs(source, bytes)?;
                                if finish_after {
                                    display.finish_source(source)?;
                                }
                                Ok(())
                            })?;
                        }
                    }
                    Some(WatchEvent::Logs(batch)) => {
                        seen_cursors.record_seen(&active.reference, batch.next_cursor);
                        if let Some(gap) = batch.gap {
                            display.finish_source(Source::Stdout)?;
                            display.finish_source(Source::Stderr)?;
                            display.notice(
                                "logs",
                                &format!("output gap {}..{} (retention exceeded)", gap.from, gap.to),
                            )?;
                        }
                        for chunk in batch.batch {
                            display.logs(chunk.source, &chunk.bytes)?;
                        }
                        if batch.finished {
                            display.finish_source(Source::Stdout)?;
                            display.finish_source(Source::Stderr)?;
                        }
                        active.logs_finished = batch.finished;
                    }
                    Some(WatchEvent::Status(snapshot)) => {
                        let state_changed = display.state != snapshot.state;
                        let previous_restart = match &display.state {
                            State::Restarting {
                                rule,
                                attempt,
                                delay_ms,
                                ..
                            } => Some((rule.clone(), *attempt, *delay_ms)),
                            _ => None,
                        };
                        if let State::Restarting {
                            previous_exit,
                            rule,
                            attempt,
                            delay_ms,
                            remaining_ms,
                        } = &snapshot.state
                            && active.last_restarting_attempt != Some(*attempt)
                        {
                            active.last_restarting_attempt = Some(*attempt);
                            active.exit_reported_for_generation = true;
                            active.help = JoinSet::new();
                            display.finish_source(Source::Stdout)?;
                            display.finish_source(Source::Stderr)?;
                            display.exited(previous_exit)?;
                            display.restarting(rule, *attempt, *delay_ms, *remaining_ms)?;
                        } else if let Some((rule, attempt, delay_ms)) = previous_restart
                            && matches!(snapshot.state, State::Running { .. })
                        {
                            active.help = JoinSet::new();
                            active.help_requested = false;
                            active.exit_reported_for_generation = false;
                            display.reset_catalog();
                            display.clear_confirmation();
                            display.restart_started(&rule, attempt, delay_ms)?;
                        }
                        display.channel = snapshot.channel;
                        display.set_state(snapshot.state);
                        if state_changed && is_cluster_session {
                            poller_refresh.notify_one();
                        }
                    }
                    Some(WatchEvent::Command(CommandEvent::Completed {
                        listener_id: origin,
                        command_id,
                        text,
                        result,
                    })) => {
                        let other = origin != listener_id;
                        if !other {
                            active.submitted.remove(&command_id);
                        }
                        display.command(&text, &result, other, &origin)?;
                    }
                    Some(WatchEvent::Command(CommandEvent::Gap { missed })) => {
                        active.submitted.clear();
                        display.notice(
                            "commands",
                            &format!("{missed} command results omitted; Listener fell behind"),
                        )?;
                    }
                    Some(WatchEvent::Command(CommandEvent::Done)) => {
                        active.commands_finished = true;
                        active.submitted.clear();
                    }
                    Some(WatchEvent::Command(CommandEvent::Ready)) => {
                        return Err(anyhow::anyhow!("unexpected repeated result Channel handshake"));
                    }
                    Some(WatchEvent::Failed(error)) => {
                        return Err(error)
                            .context("attach lost the shim; Java was not stopped automatically");
                    }
                    None => {
                        let exit = display
                            .state
                            .exit_reason()
                            .filter(|_| active.logs_finished && active.commands_finished)
                            .cloned()
                            .context("attach readers ended without authoritative completion")?;
                        if let Some(outcome) = handle_active_watch_exit(
                            &exit,
                            detaching,
                            is_cluster_session,
                            &executor,
                            &root_path,
                            &seen_cursors,
                            session_history_lines,
                            &mut next_watch_id,
                            &mut active,
                            &mut pending_switch,
                            &mut latest_cluster_status,
                            &mut display,
                            &poller_focus,
                            &poller_refresh,
                        )
                        .await?
                        {
                            return Ok(outcome);
                        }
                        display.draw(executor.traffic_stats())?;
                        continue;
                    }
                }
            }
            input = reader.events.recv(), if !detaching => {
                // Coalesce immediately queued key events before redrawing so slow TTYs skip stale frames.
                let mut current = input;
                let mut processed = 0usize;
                loop {
                    let mut submitted_line: Option<(String, bool)> = None;
                    match current {
                        None | Some(Input::Eof) => {
                            display.clear_confirmation();
                            detaching = true;
                        }
                        Some(Input::Error(error)) => {
                            return Err(error)
                                .context("attach input failed; Java was not stopped automatically");
                        }
                        Some(Input::Line(text)) => submitted_line = Some((text, false)),
                        Some(Input::Key(key))
                            if key.code == KeyCode::Enter && key.kind == KeyEventKind::Repeat => {}
                        Some(Input::Key(key)) if key.kind != KeyEventKind::Release => {
                            let is_plain_enter = key.code == KeyCode::Enter
                                && key.kind == KeyEventKind::Press
                                && !key.modifiers.intersects(
                                    KeyModifiers::ALT | KeyModifiers::CONTROL | KeyModifiers::SUPER,
                                );
                            if !is_plain_enter {
                                display.clear_confirmation();
                            }
                            if key.modifiers.contains(KeyModifiers::ALT)
                                && matches!(key.code, KeyCode::Up | KeyCode::Down)
                            {
                                if is_cluster_session {
                                    let down = key.code == KeyCode::Down;
                                    let base = pending_switch
                                        .as_ref()
                                        .and_then(|pending| pending.target.as_ref())
                                        .unwrap_or(&active.focus);
                                    if let Some(status) = &latest_cluster_status {
                                        if let Some(next) = focus::cycle_focus(status, base, down) {
                                            if let Some(previous) = pending_switch.take() {
                                                previous.abort();
                                            }
                                            let target_arg = match &next.target {
                                                FocusTarget::Root => TargetArg::Root,
                                                FocusTarget::Child { route_path, .. } => {
                                                    TargetArg::Subserver(route_path.clone())
                                                }
                                            };
                                            let seq = next_switch_seq;
                                            next_switch_seq += 1;
                                            let watch_id = next_watch_id;
                                            next_watch_id += 1;
                                            let handle = tokio::spawn(ops::run_switch(
                                                seq,
                                                watch_id,
                                                executor.clone(),
                                                root_path.clone(),
                                                target_arg,
                                                seen_cursors.clone(),
                                                session_history_lines,
                                            ));
                                            pending_switch = Some(PendingSwitch {
                                                seq,
                                                target: Some(next.target),
                                                handle,
                                            });
                                        }
                                    } else {
                                        poller_refresh.notify_one();
                                    }
                                }
                            } else if key.modifiers.contains(KeyModifiers::CONTROL) {
                                match key.code {
                                    KeyCode::Char('d') => detaching = true,
                                    KeyCode::Char('c') => spawn_focus_interrupt(
                                        &mut actions,
                                        &mut active,
                                        executor.clone(),
                                        listener_id.clone(),
                                    ),
                                    _ => {}
                                }
                            } else {
                                match key.code {
                                    KeyCode::Enter if is_plain_enter => {
                                        submitted_line = Some((display.draft().to_owned(), true));
                                    }
                                    KeyCode::Tab => {
                                        command_history.reset();
                                        display.accept_suggestion();
                                    }
                                    KeyCode::Up | KeyCode::Down => {
                                        let down = key.code == KeyCode::Down;
                                        if !display.edit_draft_for_history(|draft| {
                                            command_history.navigate(draft, down)
                                        }) {
                                            display.move_suggestion(down);
                                        }
                                    }
                                    KeyCode::Char(ch) => {
                                        command_history.reset();
                                        display.insert_char(ch);
                                    }
                                    KeyCode::Backspace => {
                                        command_history.reset();
                                        display.backspace();
                                    }
                                    KeyCode::Delete => {
                                        command_history.reset();
                                        display.delete_char();
                                    }
                                    KeyCode::Left => display.move_cursor_left(),
                                    KeyCode::Right => display.move_cursor_right(),
                                    KeyCode::Home => display.move_cursor_home(),
                                    KeyCode::End => display.move_cursor_end(),
                                    _ => {}
                                }
                            }
                        }
                        Some(Input::Key(_)) => {}
                    }
                    let had_submission = submitted_line.is_some();
                    if let Some((text, from_tui_enter)) = submitted_line {
                        match builtin::dispatch(&text, root_domain) {
                            builtin::Dispatch::Invalid { source, message } => {
                                display.clear_confirmation();
                                if from_tui_enter {
                                    display.clear_draft();
                                }
                                if display.is_tui() {
                                    command_history.record(&text);
                                }
                                sync_terminal_size(&mut display, &reader)?;
                                display.notice(source, &message)?;
                            }
                            dispatch => {
                                let policy = dispatch.validity();
                                let proceed = if !display.is_raw() && !text.is_empty() {
                                    match display.check_send_recommendation(&text, policy) {
                                        SendDecision::Send => true,
                                        SendDecision::NeedsConfirmation {
                                            reason,
                                            window_secs,
                                        } => {
                                            if !from_tui_enter {
                                                sync_terminal_size(&mut display, &reader)?;
                                                display.notice(
                                                    "confirm",
                                                    &format!(
                                                        "{reason}; send the same command again within {window_secs}s to force send"
                                                    ),
                                                )?;
                                            }
                                            false
                                        }
                                    }
                                } else {
                                    display.clear_confirmation();
                                    true
                                };
                                if proceed {
                                    if from_tui_enter {
                                        display.clear_draft();
                                    }
                                    if display.is_tui() {
                                        command_history.record(&text);
                                    }
                                    match dispatch {
                                        builtin::Dispatch::Builtin(builtin::Builtin::Detach) => {
                                            detaching = true;
                                        }
                                        builtin::Dispatch::Builtin(builtin::Builtin::Speed) => {
                                            sync_terminal_size(&mut display, &reader)?;
                                            display.toggle_speed(executor.traffic_stats())?;
                                        }
                                        builtin::Dispatch::Builtin(builtin::Builtin::Debug(
                                            args,
                                        )) => {
                                            sync_terminal_size(&mut display, &reader)?;
                                            display.debug_command(args)?;
                                        }
                                        builtin::Dispatch::Builtin(builtin::Builtin::Status(
                                            target,
                                        )) => {
                                            ensure!(
                                                status_ops.len() < 32,
                                                "too many pending status queries; Java was not stopped automatically"
                                            );
                                            status_ops.spawn(ops::run_status(
                                                executor.clone(),
                                                root_path.clone(),
                                                root_domain,
                                                active.focus.clone(),
                                                target,
                                            ));
                                        }
                                        builtin::Dispatch::Builtin(builtin::Builtin::Launch(
                                            target,
                                        )) => {
                                            ensure!(
                                                ops.len() < 32,
                                                "too many pending background operations; Java was not stopped automatically"
                                            );
                                            sync_terminal_size(&mut display, &reader)?;
                                            display.notice(
                                                "launch",
                                                &format!("Launching {}...", target.display_label()),
                                            )?;
                                            ops.spawn(ops::run_launch(
                                                executor.clone(),
                                                root_path.clone(),
                                                target,
                                            ));
                                        }
                                        builtin::Dispatch::Builtin(builtin::Builtin::Stop(
                                            None,
                                        )) => {
                                            enqueue_focus_command(
                                                &mut active,
                                                &commands,
                                                CommandPayload::GracefulStop,
                                            )?;
                                        }
                                        builtin::Dispatch::Builtin(builtin::Builtin::Stop(
                                            Some(target),
                                        )) => {
                                            ensure!(
                                                ops.len() < 32,
                                                "too many pending background operations; Java was not stopped automatically"
                                            );
                                            ops.spawn(ops::run_stop_target(
                                                executor.clone(),
                                                root_path.clone(),
                                                active.reference.server.clone(),
                                                target,
                                            ));
                                        }
                                        builtin::Dispatch::Builtin(builtin::Builtin::Kill(
                                            None,
                                        )) => {
                                            spawn_focus_kill(
                                                &mut actions,
                                                &mut active,
                                                executor.clone(),
                                                listener_id.clone(),
                                            )?;
                                        }
                                        builtin::Dispatch::Builtin(builtin::Builtin::Kill(
                                            Some(target),
                                        )) => {
                                            ensure!(
                                                ops.len() < 32,
                                                "too many pending background operations; Java was not stopped automatically"
                                            );
                                            ops.spawn(ops::run_kill_target(
                                                executor.clone(),
                                                root_path.clone(),
                                                active.reference.server.clone(),
                                                listener_id.clone(),
                                                target,
                                            ));
                                        }
                                        builtin::Dispatch::Builtin(builtin::Builtin::Switch(
                                            target,
                                        )) => {
                                            let already_focused = match &target {
                                                TargetArg::Root => active.focus.is_root(),
                                                TargetArg::Subserver(segments) => {
                                                    active.focus.matches_route(segments)
                                                }
                                            };
                                            if already_focused {
                                                sync_terminal_size(&mut display, &reader)?;
                                                display.notice(
                                                    "switch",
                                                    &format!(
                                                        "Already monitoring {}",
                                                        active.focus.label()
                                                    ),
                                                )?;
                                            } else {
                                                if let Some(previous) = pending_switch.take() {
                                                    previous.abort();
                                                }
                                                let seq = next_switch_seq;
                                                next_switch_seq += 1;
                                                let watch_id = next_watch_id;
                                                next_watch_id += 1;
                                                let pending_target = matches!(target, TargetArg::Root)
                                                    .then_some(FocusTarget::Root);
                                                let handle = tokio::spawn(ops::run_switch(
                                                    seq,
                                                    watch_id,
                                                    executor.clone(),
                                                    root_path.clone(),
                                                    target,
                                                    seen_cursors.clone(),
                                                    session_history_lines,
                                                ));
                                                pending_switch = Some(PendingSwitch {
                                                    seq,
                                                    target: pending_target,
                                                    handle,
                                                });
                                            }
                                        }
                                        builtin::Dispatch::EscapedLiteral(literal) => {
                                            enqueue_focus_command(
                                                &mut active,
                                                &commands,
                                                CommandPayload::Literal(literal.to_owned()),
                                            )?;
                                        }
                                        builtin::Dispatch::Console(line) if !line.is_empty() => {
                                            enqueue_focus_command(
                                                &mut active,
                                                &commands,
                                                CommandPayload::Literal(line.to_owned()),
                                            )?;
                                        }
                                        builtin::Dispatch::Console(_)
                                        | builtin::Dispatch::Invalid { .. } => {}
                                    }
                                }
                            }
                        }
                    }
                    processed += 1;
                    // Only coalesce TUI keystrokes; stop after any submission so confirmation UI
                    // renders and outer loop dispatches pending commands fairly.
                    if !display.is_tui() || detaching || had_submission || processed >= 64 {
                        break;
                    }
                    match reader.events.try_recv() {
                        Ok(next_event) => current = Some(next_event),
                        Err(mpsc::error::TryRecvError::Empty) => break,
                        Err(mpsc::error::TryRecvError::Disconnected) => current = None,
                    }
                }
            }
        }
        sync_terminal_size(&mut display, &reader)?;
        display.draw(executor.traffic_stats())?;
    }
}

/// Handles authoritative closure of the active watch: emits its Exit report (or auto-restart stop
/// notice) and, in a cluster session, falls back via [`focus::select_next_focus`].
///
/// Returns `Ok(Some(exit))` when the session should terminate, or `Ok(None)` when focus has
/// switched to another open cluster member.
#[allow(clippy::too_many_arguments)]
async fn handle_active_watch_exit(
    exit: &ExitReason,
    detaching: bool,
    is_cluster_session: bool,
    executor: &Executor,
    root_path: &Path,
    seen_cursors: &SeenCursors,
    session_history_lines: usize,
    next_watch_id: &mut u64,
    active: &mut ActiveWatch,
    pending_switch: &mut Option<PendingSwitch>,
    latest_cluster_status: &mut Option<StatusQueryOutput>,
    display: &mut Display,
    poller_focus: &Arc<RwLock<PollerFocus>>,
    poller_refresh: &Arc<Notify>,
) -> Result<Option<Exit>> {
    if detaching {
        if active.exit_reported_for_generation {
            display.notice("restart", "Auto-restart stopped")?;
        } else {
            display.exited(exit)?;
        }
        return Ok(Some(Exit::Completed));
    }

    if is_cluster_session {
        if let Some(switch) = pending_switch.take() {
            switch.abort();
        }
        if active.exit_reported_for_generation {
            display.notice("restart", "Auto-restart stopped")?;
        } else {
            display.exited(exit)?;
        }
        match open_fallback_focus(
            executor,
            root_path,
            &active.reference,
            seen_cursors,
            session_history_lines,
            next_watch_id,
            latest_cluster_status,
            display,
        )
        .await
        {
            Ok(Some((new_watch, new_snapshot))) => {
                apply_focus_swap(
                    active,
                    new_watch,
                    new_snapshot,
                    display,
                    poller_focus,
                    poller_refresh,
                )?;
                return Ok(None);
            }
            Ok(None) => return Ok(Some(Exit::Exited(exit.shell_code()))),
            Err(error) => {
                display.error("cluster", &error)?;
                return Ok(Some(Exit::Exited(exit.shell_code())));
            }
        }
    }

    if active.exit_reported_for_generation {
        display.notice("restart", "Auto-restart stopped; exiting")?;
    } else {
        display.exited(exit)?;
    }
    Ok(Some(Exit::Exited(exit.shell_code())))
}

#[allow(clippy::too_many_arguments)]
fn handle_op_outcome(
    outcome: OpOutcome,
    display: &mut Display,
    active: &mut ActiveWatch,
    commands: &JoinSet<(u64, String, Result<CommandResult>)>,
    actions: &mut JoinSet<(u64, String, Result<FocusAction>)>,
    seen_cursors: &mut SeenCursors,
    executor: &Executor,
    listener_id: &str,
    poller_refresh: &Arc<Notify>,
) -> Result<()> {
    match outcome {
        OpOutcome::Status { label, result } => match result {
            Ok(status) => display.status_output(label.as_deref(), &status)?,
            Err(error) => display.error("status", &error)?,
        },
        OpOutcome::Launch { label, result } => {
            poller_refresh.notify_one();
            match result {
                Ok(launched) => {
                    for warning in &launched.warnings {
                        display.notice("launch", warning)?;
                    }
                    for issue in &launched.cluster_issues {
                        display.notice("cluster", issue)?;
                    }
                    seen_cursors.record_launched(&launched.reference, launched.initial_cursor);
                    display.notice(
                        "launch",
                        &format!("Launched {label} (run {})", launched.reference.run_id),
                    )?;
                }
                Err(error) => display.error("launch", &error)?,
            }
        }
        OpOutcome::Stop { label, result } => {
            poller_refresh.notify_one();
            match result {
                Ok(TargetedAction::RouteToFocus { server }) => {
                    if active.reference.server == server {
                        enqueue_focus_command(active, commands, CommandPayload::GracefulStop)?;
                    } else {
                        display.notice(
                            "stop",
                            &format!("Focus changed before stopping {label}; retry `@stop`"),
                        )?;
                    }
                }
                Ok(TargetedAction::Notice(message)) => display.notice("stop", &message)?,
                Err(error) => display.error("stop", &error)?,
            }
        }
        OpOutcome::Kill { label, result } => {
            poller_refresh.notify_one();
            match result {
                Ok(TargetedAction::RouteToFocus { server }) => {
                    if active.reference.server == server {
                        spawn_focus_kill(actions, active, executor.clone(), listener_id.to_owned())?;
                    } else {
                        display.notice(
                            "kill",
                            &format!("Focus changed before killing {label}; retry `@kill`"),
                        )?;
                    }
                }
                Ok(TargetedAction::Notice(message)) => display.notice("kill", &message)?,
                Err(error) => display.error("kill", &error)?,
            }
        }
        OpOutcome::Switch { .. } => {}
    }
    Ok(())
}

/// Queries fresh cluster status and opens the next open focus according to [`focus::select_next_focus`],
/// retrying past any candidate that exited concurrently before `SubscribeStatus` connected.
#[allow(clippy::too_many_arguments)]
async fn open_fallback_focus(
    executor: &Executor,
    root_path: &Path,
    closed_ref: &ShimRef,
    seen_cursors: &SeenCursors,
    session_history_lines: usize,
    next_watch_id: &mut u64,
    latest_cluster_status: &mut Option<StatusQueryOutput>,
    display: &mut Display,
) -> Result<Option<(ActiveWatch, Snapshot)>> {
    let mut excluded = vec![closed_ref.clone()];
    for _ in 0..16 {
        let status = shim_support::status_query(
            executor,
            root_path.to_path_buf(),
            Some(HostDomain::Node),
            false,
        )
        .await?;
        *latest_cluster_status = Some(status.clone());
        if display.is_tui() {
            display.set_cluster_status(status.clone(), None);
        }
        let Some(selected) = focus::select_next_focus(&status, &excluded) else {
            return Ok(None);
        };
        let watch_id = *next_watch_id;
        *next_watch_id += 1;
        let domain = selected.target.domain(HostDomain::Node);
        let log_mode = seen_cursors.log_open_mode(&selected.reference, session_history_lines);
        match ActiveWatch::open(
            watch_id,
            executor,
            selected.target,
            selected.reference.clone(),
            domain,
            log_mode,
        )
        .await
        {
            Ok((watch, snapshot)) if !snapshot.state.is_exited() => {
                return Ok(Some((watch, snapshot)));
            }
            Ok(_) | Err(_) => {
                // Candidate exited concurrently (e.g. during cascading shutdown); skip and try next.
                excluded.push(selected.reference);
            }
        }
    }
    Ok(None)
}

fn apply_focus_swap(
    active: &mut ActiveWatch,
    mut new_watch: ActiveWatch,
    new_snapshot: Snapshot,
    display: &mut Display,
    poller_focus: &Arc<RwLock<PollerFocus>>,
    poller_refresh: &Arc<Notify>,
) -> Result<()> {
    let label = new_watch.focus.label();
    let route_path = new_watch.focus.route_path().map(<[String]>::to_vec);
    let next_poller_focus = PollerFocus::from_target(&new_watch.focus);

    display.set_focus(new_snapshot.state.clone(), new_snapshot.channel, route_path, true)?;
    display.switch_divider(&label)?;
    sync_initial_restarting_state(display, &mut new_watch, &new_snapshot.state)?;

    *active = new_watch;
    *poller_focus
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = next_poller_focus;
    poller_refresh.notify_one();
    Ok(())
}

fn sync_initial_restarting_state(
    display: &mut Display,
    watch: &mut ActiveWatch,
    state: &State,
) -> Result<()> {
    if let State::Restarting {
        previous_exit,
        rule,
        attempt,
        delay_ms,
        remaining_ms,
    } = state
    {
        watch.last_restarting_attempt = Some(*attempt);
        watch.exit_reported_for_generation = true;
        display.exited(previous_exit)?;
        display.restarting(rule, *attempt, *delay_ms, *remaining_ms)?;
    }
    Ok(())
}

fn enqueue_focus_command(
    active: &mut ActiveWatch,
    commands: &JoinSet<(u64, String, Result<CommandResult>)>,
    payload: CommandPayload,
) -> Result<()> {
    ensure!(
        active.pending_commands.len() + commands.len() < 32,
        "too many pending console commands; Java was not stopped automatically"
    );
    active.pending_commands.push_back(payload);
    Ok(())
}

fn spawn_focus_kill(
    actions: &mut JoinSet<(u64, String, Result<FocusAction>)>,
    active: &mut ActiveWatch,
    executor: Executor,
    listener_id: String,
) -> Result<()> {
    ensure!(
        actions.len() < 32,
        "too many pending control actions; Java was not stopped automatically"
    );
    let watch_id = active.id;
    let reference = active.reference.clone();
    let expected_domain = Some(active.domain);
    let id = uuid::Uuid::new_v4().to_string();
    active.submitted.insert(id.clone());
    actions.spawn(async move {
        let result = shim_support::send_kill(
            &executor,
            &reference,
            expected_domain,
            &listener_id,
            id.clone(),
        )
        .await
        .map(FocusAction::Kill);
        (watch_id, id, result)
    });
    Ok(())
}

fn spawn_focus_interrupt(
    actions: &mut JoinSet<(u64, String, Result<FocusAction>)>,
    active: &mut ActiveWatch,
    executor: Executor,
    listener_id: String,
) {
    if actions.len() >= 2 {
        return;
    }
    let watch_id = active.id;
    let reference = active.reference.clone();
    let expected_domain = Some(active.domain);
    let id = uuid::Uuid::new_v4().to_string();
    active.submitted.insert(id.clone());
    actions.spawn(async move {
        let result = ops::run_interrupt(
            executor,
            reference,
            expected_domain,
            listener_id,
            id.clone(),
        )
        .await;
        (watch_id, id, result)
    });
}

fn sync_terminal_size(display: &mut Display, reader: &input::Reader) -> Result<()> {
    if display.has_terminal_resized() {
        let _keyboard = reader.pause();
        display.sync_terminal_size()?;
    }
    Ok(())
}

async fn follow_cluster_status(
    executor: &Executor,
    root_path: PathBuf,
    focus: Arc<RwLock<PollerFocus>>,
    refresh: Arc<Notify>,
    interval: Duration,
    updates: &mpsc::Sender<PolledClusterStatus>,
) {
    loop {
        let current_focus = focus
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let polled = match current_focus {
            PollerFocus::Root => shim_support::status_query(
                executor,
                root_path.clone(),
                Some(HostDomain::Node),
                false,
            )
            .await
            .ok()
            .map(|root| PolledClusterStatus {
                root,
                focused: None,
                focus_server: None,
            }),
            PollerFocus::Child { server, domain } => {
                let (root_res, focused_res) = tokio::join!(
                    shim_support::status_query(
                        executor,
                        root_path.clone(),
                        Some(HostDomain::Node),
                        false,
                    ),
                    shim_support::full_status(executor, server.clone(), Some(domain)),
                );
                root_res.ok().map(|root| PolledClusterStatus {
                    root,
                    focused: focused_res.ok(),
                    focus_server: Some(server),
                })
            }
        };
        if let Some(polled) = polled
            && updates.send(polled).await.is_err()
        {
            return;
        }
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            _ = refresh.notified() => {}
        }
    }
}
