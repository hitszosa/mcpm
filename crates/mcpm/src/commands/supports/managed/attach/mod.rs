//! Shared Local/Remote attach flow; input, logs, status and control requests remain independent.

use std::{collections::HashSet, path::PathBuf, time::Duration};

use anyhow::{Context, Result, ensure};
use crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
use kacco::{
    operations::{
        shim::{self, *},
        status::StatusQueryOutput,
    },
    workspace::HostDomain,
};
use kacco_exec::service::Executor;
use tokio::{
    sync::mpsc,
    task::{JoinHandle, JoinSet},
};

use super::{
    shim_support::{self, logs as history},
    status::DEFAULT_DYNAMIC_INTERVAL,
};
use crate::{
    commands::{CommandOutcome as Exit, execution::Runtime},
    display::{
        server::attach::{Display, SendDecision, help_page_count},
        workspace::format_exit,
    },
    server::RemoteInfo,
    ssh::SshArgs,
};

mod builtin;
mod command_history;
mod input;

use input::Input;

const MAX_HELP_PAGES: usize = 99;

/// Parameters for attaching to an existing managed Java instance.
#[derive(Debug)]
pub(crate) struct AttachRequest {
    pub(crate) server: PathBuf,
    pub(crate) expected_domain: Option<HostDomain>,
    pub(crate) history_lines: Option<usize>,
    pub(crate) no_ui: bool,
    pub(crate) input_height: u16,
}

/// Connects to an existing managed instance and enters the interactive/console/raw attach loop.
pub(crate) fn run(request: AttachRequest, ssh: SshArgs) -> Result<Exit> {
    let runtime = Runtime::new()?;
    runtime.block_on(async move {
        let (executor, server, remote) = shim_support::connect(ssh, request.server).await?;
        let snapshot = shim_support::inspect(&executor, server, request.expected_domain).await?;
        if let State::Exited { reason } = &snapshot.state {
            anyhow::bail!(
                "Java has exited ({}); use launch to start a new instance",
                format_exit(reason)
            );
        }
        let domain = snapshot.domain();
        flow(
            executor,
            snapshot.reference,
            remote,
            Some(domain),
            None,
            Some(request.history_lines.unwrap_or_else(|| {
                crossterm::terminal::size().map_or(24, |(_, height)| height as usize)
            })),
            request.no_ui,
            request.input_height,
        )
        .await
    })
}

enum Update {
    Logs(LogBatch),
    History(Vec<(Source, Vec<u8>)>),
    Status(Snapshot),
    NodeStatus(StatusQueryOutput),
    Command(CommandEvent),
    Failed(anyhow::Error),
}

enum Action {
    Command(CommandResult),
    Kill(KillResult),
}

struct Tasks(Vec<JoinHandle<()>>);
impl Drop for Tasks {
    fn drop(&mut self) {
        for task in &self.0 {
            task.abort();
        }
    }
}

/// Runs the live attachment loop for an already-connected Host shim handle.
#[expect(
    clippy::too_many_arguments,
    reason = "Direct connected handoff from attach, launch, and dynamic status"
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
    let snapshot = tokio::time::timeout(status_timeout, status_channel.next())
        .await
        .context("initial state Channel snapshot timed out; Java's exit is not confirmed")?
        .context("state Channel closed without an initial snapshot")??;
    let domain = snapshot.domain();
    let expected_domain = Some(domain);
    let initially_exited = snapshot.state.is_exited();
    let mut display = Display::new(
        no_ui,
        input_height,
        snapshot.state,
        snapshot.channel,
        remote,
        executor.traffic_stats(),
    )?;
    display.builtin_hints(builtin::hints(domain));
    let mut reader = input::Reader::new(display.is_tui())?;
    let mut diagnostics_open = display.is_tui();
    #[cfg(unix)]
    let mut interrupts =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    #[cfg(windows)]
    let mut interrupts = tokio::signal::windows::ctrl_c()?;
    let listener_id = uuid::Uuid::new_v4().to_string();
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
    let (updates, mut events) = mpsc::channel(8);
    let mut task_handles = vec![
        tokio::spawn({
            let executor = executor.clone();
            let reference = reference.clone();
            let updates = updates.clone();
            async move {
                let result = follow_logs(
                    &executor,
                    &reference,
                    expected_domain,
                    cursor,
                    history_lines,
                    snapshot.logs,
                    &updates,
                )
                .await;
                if let Err(error) = result {
                    let _ = updates.send(Update::Failed(error)).await;
                }
            }
        }),
        tokio::spawn({
            let updates = updates.clone();
            async move {
                if let Err(error) =
                    follow_status(status_channel, status_timeout, initially_exited, &updates).await
                {
                    let _ = updates.send(Update::Failed(error)).await;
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
                        updates.send(Update::Command(event)).await?;
                        if done {
                            return Ok::<_, anyhow::Error>(());
                        }
                    }
                    anyhow::bail!("command result Channel closed before Done")
                }
                .await;
                if let Err(error) = result {
                    let _ = updates.send(Update::Failed(error)).await;
                }
            }
        }),
    ];
    if domain == HostDomain::Node && display.is_tui() {
        let executor = executor.clone();
        let server = reference.server.clone();
        let updates = updates.clone();
        task_handles.push(tokio::spawn(async move {
            follow_node_status(&executor, server, DEFAULT_DYNAMIC_INTERVAL, &updates).await;
        }));
    }
    let _tasks = Tasks(task_handles);
    drop(updates);
    let mut actions = JoinSet::new();
    let mut commands = JoinSet::new();
    let mut help = JoinSet::new();
    let mut help_requested = false;
    let mut last_restarting_attempt: Option<u32> = None;
    let mut exit_reported_for_generation = false;
    let mut pending: std::collections::VecDeque<CommandPayload> = std::collections::VecDeque::new();
    let mut command_history = command_history::CommandHistory::default();
    let mut finished = false;
    let mut submitted = HashSet::new();
    let mut commands_finished = false;
    let mut detaching = false;
    let mut redraw = tokio::time::interval(Duration::from_millis(100));
    redraw.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut restart_redraw = tokio::time::interval(Duration::from_millis(50));
    restart_redraw.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    {
        sync_terminal_size(&mut display, &reader)?;
        if let State::Restarting {
            previous_exit,
            rule,
            attempt,
            delay_ms,
            remaining_ms,
        } = &display.state.clone()
        {
            last_restarting_attempt = Some(*attempt);
            exit_reported_for_generation = true;
            display.exited(previous_exit)?;
            display.restarting(rule, *attempt, *delay_ms, *remaining_ms)?;
        }
        display.draw(executor.traffic_stats())?;
    }
    loop {
        if domain == HostDomain::Server
            && !help_requested
            && !detaching
            && display.is_tui()
            && display.state.rcon_status() == Some(RconStatus::Connected)
        {
            help_requested = true;
            let executor = executor.clone();
            let reference = reference.clone();
            let listener_id = listener_id.clone();
            help.spawn(async move {
                fetch_help_pages(&executor, &reference, expected_domain, &listener_id).await
            });
        }
        if commands.is_empty()
            && let Some(payload) = pending.pop_front()
        {
            let executor = executor.clone();
            let reference = reference.clone();
            let listener_id = listener_id.clone();
            let id = uuid::Uuid::new_v4().to_string();
            submitted.insert(id.clone());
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
                (id, result)
            });
        }
        if detaching {
            help.abort_all();
        }
        if detaching
            && actions.is_empty()
            && commands.is_empty()
            && pending.is_empty()
            && help.is_empty()
            && submitted.is_empty()
        {
            return Ok(Exit::Completed);
        }
        if finished
            && commands_finished
            && let Some(exit) = display.state.exit_reason().cloned()
        {
            sync_terminal_size(&mut display, &reader)?;
            if exit_reported_for_generation {
                display.notice("restart", "Auto-restart stopped; exiting")?;
            } else {
                display.exited(&exit)?;
            }
            return Ok(Exit::Exited(exit.shell_code()));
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
                spawn_interrupt(
                    &mut actions,
                    &mut submitted,
                    executor.clone(),
                    reference.clone(),
                    expected_domain,
                    listener_id.clone(),
                );
            }
            result = help.join_next(), if !help.is_empty() => {
                match result.context("help task disappeared")? {
                    Ok(pages) => display.help_result(pages.as_deref()),
                    Err(error) if error.is_cancelled() => {}
                    Err(_) => display.help_result(None),
                }
            }
            command = commands.join_next(), if !commands.is_empty() => {
                sync_terminal_size(&mut display, &reader)?;
                match command.context("console command disappeared")? {
                    Ok((id, Ok(result))) => {
                        if result.status != CommandStatus::Accepted {
                            submitted.remove(&id);
                            display.notice("command", result.diagnostic.as_deref().unwrap_or("Java has exited"))?;
                        }
                    }
                    Ok((id, Err(error))) => { submitted.remove(&id); display.notice("command", &format!("{error:#}"))?; }
                    Err(error) => return Err(error).context("console command task failed; Java was not stopped automatically"),
                }
            }
            action = actions.join_next(), if !actions.is_empty() => {
                sync_terminal_size(&mut display, &reader)?;
                match action.context("control action disappeared")? {
                    Ok((id, Ok(Action::Command(result)))) => {
                        if result.status != CommandStatus::Accepted {
                            submitted.remove(&id);
                            display.notice("command", result.diagnostic.as_deref().unwrap_or("Java has exited"))?;
                        }
                    }
                    Ok((id, Ok(Action::Kill(result)))) => {
                        if result == KillResult::AlreadyExited { submitted.remove(&id); display.notice("kill", "Java has exited")?; }
                    }
                    Ok((id, Err(error))) => { submitted.remove(&id); display.notice("control", &format!("{error:#}"))?; }
                    Err(error) => return Err(error).context("attach control task failed; Java was not stopped automatically"),
                }
            }
            event = events.recv() => {
                sync_terminal_size(&mut display, &reader)?;
                match event {
                Some(Update::History(lines)) => {
                    if !lines.is_empty() { display.history_divider()?; }
                    history::emit_history(lines, |source, bytes, finish_after| {
                        display.logs(source, bytes)?;
                        if finish_after {
                            display.finish_source(source)?;
                        }
                        Ok(())
                    })?;
                }
                Some(Update::Logs(batch)) => {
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
                    finished = batch.finished;
                }
                Some(Update::Status(snapshot)) => {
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
                        && last_restarting_attempt != Some(*attempt)
                    {
                        last_restarting_attempt = Some(*attempt);
                        exit_reported_for_generation = true;
                        help = JoinSet::new();
                        display.finish_source(Source::Stdout)?;
                        display.finish_source(Source::Stderr)?;
                        display.exited(previous_exit)?;
                        display.restarting(rule, *attempt, *delay_ms, *remaining_ms)?;
                    } else if let Some((rule, attempt, delay_ms)) = previous_restart
                        && matches!(snapshot.state, State::Running { .. })
                    {
                        help = JoinSet::new();
                        help_requested = false;
                        exit_reported_for_generation = false;
                        display.reset_catalog();
                        display.clear_confirmation();
                        display.restart_started(&rule, attempt, delay_ms)?;
                    }
                    display.channel = snapshot.channel;
                    display.set_state(snapshot.state);
                }
                Some(Update::NodeStatus(status)) => {
                    display.set_node_status(status);
                }
                Some(Update::Command(CommandEvent::Completed { listener_id: origin, command_id, text, result })) => {
                    let other = origin != listener_id;
                    if !other { submitted.remove(&command_id); }
                    display.command(&text, &result, other, &origin)?;
                }
                Some(Update::Command(CommandEvent::Gap { missed })) => {
                    submitted.clear();
                    display.notice("commands", &format!("{missed} command results omitted; Listener fell behind"))?;
                }
                Some(Update::Command(CommandEvent::Done)) => { commands_finished = true; submitted.clear(); }
                Some(Update::Command(CommandEvent::Ready)) => return Err(anyhow::anyhow!("unexpected repeated result Channel handshake")),
                Some(Update::Failed(error)) => return Err(error).context("attach lost the shim; Java was not stopped automatically"),
                None => {
                    let exit = display
                        .state
                        .exit_reason()
                        .filter(|_| finished && commands_finished)
                        .cloned()
                        .context("attach readers ended without authoritative completion")?;
                    if exit_reported_for_generation {
                        display.notice("restart", "Auto-restart stopped; exiting")?;
                    } else {
                        display.exited(&exit)?;
                    }
                    return Ok(Exit::Exited(exit.shell_code()));
                }
                }
            },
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
                        Some(Input::Error(error)) => return Err(error).context("attach input failed; Java was not stopped automatically"),
                        Some(Input::Line(text)) => submitted_line = Some((text, false)),
                        Some(Input::Key(key)) if key.code == KeyCode::Enter && key.kind == KeyEventKind::Repeat => {},
                        Some(Input::Key(key)) if key.kind != KeyEventKind::Release => {
                            let is_plain_enter = key.code == KeyCode::Enter
                                && key.kind == KeyEventKind::Press
                                && !key.modifiers.intersects(KeyModifiers::ALT | KeyModifiers::CONTROL | KeyModifiers::SUPER);
                            if !is_plain_enter {
                                display.clear_confirmation();
                            }
                            if key.modifiers.contains(KeyModifiers::ALT) && matches!(key.code, KeyCode::Up | KeyCode::Down) {
                                sync_terminal_size(&mut display, &reader)?;
                                display.resize_input(key.code == KeyCode::Up)?;
                            } else if key.modifiers.contains(KeyModifiers::CONTROL) {
                                match key.code {
                                    KeyCode::Char('d') => detaching = true,
                                    KeyCode::Char('c') => spawn_interrupt(
                                        &mut actions,
                                        &mut submitted,
                                        executor.clone(),
                                        reference.clone(),
                                        expected_domain,
                                        listener_id.clone(),
                                    ),
                                    _ => {},
                                }
                            } else {
                                match key.code {
                                    KeyCode::Enter if is_plain_enter => { submitted_line = Some((display.draft().to_owned(), true)); }
                                    KeyCode::Tab => { command_history.reset(); display.accept_suggestion(); }
                                    KeyCode::Up | KeyCode::Down => {
                                        let down = key.code == KeyCode::Down;
                                        if !display.edit_draft_for_history(|draft| command_history.navigate(draft, down)) {
                                            display.move_suggestion(down);
                                        }
                                    }
                                    KeyCode::Char(ch) => { command_history.reset(); display.insert_char(ch); }
                                    KeyCode::Backspace => { command_history.reset(); display.backspace(); }
                                    KeyCode::Delete => { command_history.reset(); display.delete_char(); }
                                    KeyCode::Left => display.move_cursor_left(),
                                    KeyCode::Right => display.move_cursor_right(),
                                    KeyCode::Home => display.move_cursor_home(),
                                    KeyCode::End => display.move_cursor_end(),
                                    _ => {},
                                }
                            }
                        }
                        Some(Input::Key(_)) => {},
                    }
                    let had_submission = submitted_line.is_some();
                    if let Some((text, from_tui_enter)) = submitted_line {
                        match builtin::dispatch(&text) {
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
                                        builtin::Dispatch::Builtin(builtin::Builtin::Kill) => {
                                            ensure!(
                                                actions.len() < 32,
                                                "too many pending control actions; Java was not stopped automatically"
                                            );
                                            let executor = executor.clone();
                                            let reference = reference.clone();
                                            let listener_id = listener_id.clone();
                                            let id = uuid::Uuid::new_v4().to_string();
                                            submitted.insert(id.clone());
                                            actions.spawn(async move {
                                                let result = shim_support::send_kill(
                                                    &executor,
                                                    &reference,
                                                    expected_domain,
                                                    &listener_id,
                                                    id.clone(),
                                                )
                                                .await
                                                .map(Action::Kill);
                                                (id, result)
                                            });
                                        }
                                        builtin::Dispatch::Builtin(builtin::Builtin::Stop) => {
                                            ensure!(
                                                pending.len() + commands.len() < 32,
                                                "too many pending console commands; Java was not stopped automatically"
                                            );
                                            pending.push_back(CommandPayload::GracefulStop);
                                        }
                                        builtin::Dispatch::EscapedLiteral(literal) => {
                                            ensure!(
                                                pending.len() + commands.len() < 32,
                                                "too many pending console commands; Java was not stopped automatically"
                                            );
                                            pending
                                                .push_back(CommandPayload::Literal(literal.to_owned()));
                                        }
                                        builtin::Dispatch::Console(line) if !line.is_empty() => {
                                            ensure!(
                                                pending.len() + commands.len() < 32,
                                                "too many pending console commands; Java was not stopped automatically"
                                            );
                                            pending
                                                .push_back(CommandPayload::Literal(line.to_owned()));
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

fn sync_terminal_size(display: &mut Display, reader: &input::Reader) -> Result<()> {
    if display.has_terminal_resized() {
        let _keyboard = reader.pause();
        display.sync_terminal_size()?;
    }
    Ok(())
}

async fn follow_logs(
    executor: &Executor,
    reference: &ShimRef,
    expected_domain: Option<HostDomain>,
    cursor: Option<u64>,
    history_lines: Option<usize>,
    range: CursorRange,
    updates: &mpsc::Sender<Update>,
) -> Result<()> {
    let mut opened = history::open(
        executor,
        reference,
        expected_domain,
        cursor,
        &range,
        history_lines,
    )
    .await?;
    if history_lines.is_some_and(|limit| limit > 0) {
        updates
            .send(Update::History(opened.history.drain(..).collect()))
            .await?;
    }
    if let Some(batch) = opened.pending
        && (!batch.batch.is_empty() || batch.gap.is_some() || batch.finished)
    {
        updates.send(Update::Logs(batch)).await?;
    }
    while let Some(batch) = opened.channel.next().await {
        updates.send(Update::Logs(batch?)).await?;
    }
    Ok(())
}

async fn follow_status(
    mut channel: kacco_exec::operation::StreamingOutput<Snapshot>,
    timeout: Duration,
    mut exited: bool,
    updates: &mpsc::Sender<Update>,
) -> Result<()> {
    loop {
        match tokio::time::timeout(timeout, channel.next())
            .await
            .context("state Channel heartbeat timed out; Java's exit is not confirmed")?
        {
            Some(snapshot) => {
                let snapshot = snapshot?;
                exited = snapshot.state.is_exited();
                updates.send(Update::Status(snapshot)).await?;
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

fn spawn_interrupt(
    actions: &mut JoinSet<(String, Result<Action>)>,
    submitted: &mut HashSet<String>,
    executor: Executor,
    reference: ShimRef,
    expected_domain: Option<HostDomain>,
    listener_id: String,
) {
    if actions.len() >= 2 {
        return;
    }
    let id = uuid::Uuid::new_v4().to_string();
    submitted.insert(id.clone());
    actions.spawn(async move {
        let result = async {
            let info = executor
                .call::<Inspect>(InspectInput {
                    server: Some(reference.server.clone()),
                    run_id: Some(reference.run_id.clone()),
                    expected_domain,
                })
                .await?;
            match info.state {
                State::Running { .. } | State::Restarting { .. } if !info.state.is_stopping() => {
                    shim_support::send_command(
                        &executor,
                        &reference,
                        expected_domain,
                        &listener_id,
                        id.clone(),
                        CommandPayload::GracefulStop,
                        CommandVisibility::User,
                    )
                    .await
                    .map(Action::Command)
                }
                State::Running { .. }
                | State::Restarting { .. }
                | State::Stopping { .. }
                | State::Killing => shim_support::send_kill(
                    &executor,
                    &reference,
                    expected_domain,
                    &listener_id,
                    id.clone(),
                )
                .await
                .map(Action::Kill),
                State::Exited { .. } => Ok(Action::Kill(KillResult::AlreadyExited)),
            }
        }
        .await;
        (id, result)
    });
}

async fn follow_node_status(
    executor: &Executor,
    server: PathBuf,
    interval: Duration,
    updates: &mpsc::Sender<Update>,
) {
    loop {
        if let Ok(status) =
            shim_support::status_query(executor, server.clone(), Some(HostDomain::Node), false)
                .await
            && updates.send(Update::NodeStatus(status)).await.is_err()
        {
            return;
        }
        tokio::time::sleep(interval).await;
    }
}
