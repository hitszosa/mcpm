//! Two-state session output sink (`Display` for TUI/Console vs `JsonEventPump` for `--json`
//! NDJSON), keeping the live `attach` event loop completely decoupled from UI state.

use std::io;

use anyhow::Result;
use kacco::{
    operations::{
        shim::{CommandResult, ExitReason, Gap, RuntimeChannel, Source, State},
        status::StatusQueryOutput,
    },
    workspace::HostDomain,
};
use kacco_exec::messaging::SessionTrafficStats;

use super::{
    builtin,
    ui::{Display, SendDecision, ValidityPolicy},
    watch::ActiveWatch,
};
use crate::{
    commands::supports::managed::shim_support::logs as history,
    diagnostics,
    output::{
        self, OutputFormat, StableLabel, ToJson,
        shared::managed::{
            attach::{self, json::AttachEvent},
            launch::channel_labels,
            logs::{LogLineFramer, json::LogEntry},
            status as status_contract,
        },
    },
    server::RemoteInfo,
};

/// Active output backend for one `attach` session.
pub(super) enum SessionSink {
    Display(Box<Display>),
    Json(JsonEventPump),
}

impl SessionSink {
    /// Initializes either the TUI/Console [`Display`] or the zero-UI [`JsonEventPump`].
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        format: OutputFormat,
        input_height: u16,
        root_domain: HostDomain,
        is_cluster_session: bool,
        active: &ActiveWatch,
        root_remote: Option<RemoteInfo>,
        initial_cluster_status: Option<&StatusQueryOutput>,
        traffic: Option<SessionTrafficStats>,
    ) -> Result<Self> {
        match format {
            OutputFormat::Tui | OutputFormat::Console => {
                let mut display = Display::new(
                    format == OutputFormat::Tui,
                    input_height,
                    active.state.clone(),
                    active.channel,
                    root_remote,
                    traffic,
                )?;
                display.builtin_hints(builtin::hints(root_domain));
                if is_cluster_session {
                    display.set_focus(
                        active.state.clone(),
                        active.channel,
                        active.focus.route_path().map(<[String]>::to_vec),
                        true,
                    )?;
                    if let Some(status) = initial_cluster_status {
                        display.set_cluster_status(status.clone(), None);
                    }
                }
                Ok(Self::Display(Box::new(display)))
            }
            OutputFormat::Json => {
                let mut pump = JsonEventPump::new(root_remote);
                pump.emit_focus(active)?;
                Ok(Self::Json(pump))
            }
            OutputFormat::Tsv => unreachable!("attach does not support TSV output"),
        }
    }

    pub(super) fn is_tui(&self) -> bool {
        matches!(self, Self::Display(display) if display.is_tui())
    }

    /// Double-Enter confirmation guard applies only to TUI or interactive Console prompts;
    /// JSON mode and piped non-interactive stdin always skip confirmation.
    pub(super) fn requires_send_confirmation(&self) -> bool {
        match self {
            Self::Display(display) => display.is_tui() || output::prompts_enabled(),
            Self::Json(_) => false,
        }
    }

    pub(super) fn check_send_recommendation(
        &mut self,
        text: &str,
        policy: ValidityPolicy,
    ) -> SendDecision {
        match self {
            Self::Display(display) => display.check_send_recommendation(text, policy),
            Self::Json(_) => SendDecision::Send,
        }
    }

    pub(super) fn clear_confirmation(&mut self) {
        if let Self::Display(display) = self {
            display.clear_confirmation();
        }
    }

    pub(super) fn expire_confirmation(&mut self) {
        if let Self::Display(display) = self {
            display.expire_confirmation();
        }
    }

    pub(super) fn reset_catalog(&mut self) {
        if let Self::Display(display) = self {
            display.reset_catalog();
        }
    }

    pub(super) fn help_result(&mut self, pages: Option<&[String]>) {
        if let Self::Display(display) = self {
            display.help_result(pages);
        }
    }

    pub(super) fn set_cluster_status(
        &mut self,
        status: StatusQueryOutput,
        focused: Option<kacco::operations::shim::FullStatusOutput>,
    ) {
        if let Self::Display(display) = self {
            display.set_cluster_status(status, focused);
        }
    }

    pub(super) async fn recv_diagnostic(&mut self) -> Option<(Vec<u8>, usize)> {
        match self {
            Self::Display(display) => display.diagnostics.recv().await,
            Self::Json(_) => std::future::pending().await,
        }
    }

    pub(super) fn diagnostic(&mut self, bytes: &[u8], dropped: usize) -> Result<()> {
        if let Self::Display(display) = self {
            display.diagnostic(bytes, dropped)?;
        }
        Ok(())
    }

    pub(super) fn draw(&mut self, traffic: Option<SessionTrafficStats>) -> Result<()> {
        if let Self::Display(display) = self {
            display.draw(traffic)?;
        }
        Ok(())
    }

    pub(super) fn emit_initial_divider(&mut self, active: &ActiveWatch) -> Result<()> {
        if let Self::Display(display) = self
            && !active.focus.is_root()
        {
            display.switch_divider(&active.focus.label())?;
        }
        Ok(())
    }

    pub(super) fn emit_focus_swap(&mut self, active: &ActiveWatch) -> Result<()> {
        match self {
            Self::Display(display) => {
                let label = active.focus.label();
                let route_path = active.focus.route_path().map(<[String]>::to_vec);
                display.set_focus(active.state.clone(), active.channel, route_path, true)?;
                display.switch_divider(&label)?;
                Ok(())
            }
            Self::Json(pump) => {
                pump.finish_logs()?;
                pump.framer.reset();
                pump.emit_focus(active)
            }
        }
    }

    pub(super) fn emit_history(
        &mut self,
        active: &ActiveWatch,
        lines: Vec<history::HistoryLine>,
        history_cursor: u64,
        history_gap: Option<Gap>,
        omitted_lines: usize,
        incremental: bool,
    ) -> Result<()> {
        match self {
            Self::Display(display) => {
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
                    history::emit_history(lines, |line, finish_after| {
                        display.logs(line.source, &line.bytes)?;
                        if finish_after {
                            display.finish_source(line.source)?;
                        }
                        Ok(())
                    })?;
                }
                Ok(())
            }
            Self::Json(pump) => {
                pump.write(&AttachEvent::HistoryMeta {
                    run_id: active.reference.run_id.clone(),
                    history_cursor,
                    incremental,
                    omitted_lines,
                    gap: history_gap.as_ref().map(ToJson::to_json),
                })?;
                if !lines.is_empty() {
                    history::emit_history(lines, |line, finish_after| {
                        pump.push_log_chunk(line.source, line.cursor_start, &line.bytes)?;
                        if finish_after {
                            pump.finish_source(line.source)?;
                        }
                        Ok(())
                    })?;
                }
                Ok(())
            }
        }
    }

    pub(super) fn emit_log_gap(&mut self, gap: &Gap) -> Result<()> {
        match self {
            Self::Display(display) => {
                display.finish_source(Source::Stdout)?;
                display.finish_source(Source::Stderr)?;
                display.notice(
                    "logs",
                    &format!("output gap {}..{} (retention exceeded)", gap.from, gap.to),
                )
            }
            Self::Json(pump) => {
                pump.finish_logs()?;
                pump.write(&AttachEvent::LogGap(gap.to_json()))
            }
        }
    }

    pub(super) fn emit_log_chunk(&mut self, source: Source, seq: u64, bytes: &[u8]) -> Result<()> {
        match self {
            Self::Display(display) => display.logs(source, bytes),
            Self::Json(pump) => pump.push_log_chunk(source, seq, bytes),
        }
    }

    pub(super) fn finish_logs(&mut self) -> Result<()> {
        match self {
            Self::Display(display) => {
                display.finish_source(Source::Stdout)?;
                display.finish_source(Source::Stderr)
            }
            Self::Json(pump) => pump.finish_logs(),
        }
    }

    pub(super) fn emit_state(&mut self, active: &ActiveWatch) -> Result<()> {
        match self {
            Self::Display(display) => {
                display.channel = active.channel;
                display.set_state(active.state.clone());
                Ok(())
            }
            Self::Json(pump) => pump.emit_state_if_changed(active),
        }
    }

    pub(super) fn emit_restarting(
        &mut self,
        active: &ActiveWatch,
        previous_exit: &ExitReason,
        rule: &str,
        attempt: u32,
        delay_ms: u64,
        remaining_ms: u64,
    ) -> Result<()> {
        match self {
            Self::Display(display) => display.restarting(rule, attempt, delay_ms, remaining_ms),
            Self::Json(pump) => pump.write(&AttachEvent::Restarting {
                run_id: active.reference.run_id.clone(),
                previous_exit: previous_exit.to_json(),
                rule: rule.to_owned(),
                attempt,
                delay_ms,
                remaining_ms,
            }),
        }
    }

    pub(super) fn emit_restart_started(
        &mut self,
        active: &ActiveWatch,
        rule: &str,
        attempt: u32,
        delay_ms: u64,
    ) -> Result<()> {
        match self {
            Self::Display(display) => display.restart_started(rule, attempt, delay_ms),
            Self::Json(pump) => pump.write(&AttachEvent::RestartStarted {
                run_id: active.reference.run_id.clone(),
                rule: rule.to_owned(),
                attempt,
                delay_ms,
            }),
        }
    }

    pub(super) fn emit_command(
        &mut self,
        origin: &str,
        command_id: &str,
        command: &str,
        result: &CommandResult,
        from_other_listener: bool,
    ) -> Result<()> {
        match self {
            Self::Display(display) => {
                display.command(command, result, from_other_listener, origin)
            }
            Self::Json(pump) => pump.write(&AttachEvent::Command {
                listener_id: origin.to_owned(),
                from_other_listener,
                command_id: command_id.to_owned(),
                command: command.to_owned(),
                status: result.status.stable_label().to_owned(),
                channel: result.channel.stable_label().to_owned(),
                outcome: result.result.stable_label().to_owned(),
                output: result.output.clone(),
                diagnostic: result.diagnostic.clone(),
            }),
        }
    }

    pub(super) fn emit_command_gap(&mut self, missed: u64) -> Result<()> {
        match self {
            Self::Display(display) => display.notice(
                "commands",
                &format!("{missed} command results omitted; Listener fell behind"),
            ),
            Self::Json(pump) => pump.write(&AttachEvent::CommandGap { missed }),
        }
    }

    pub(super) fn emit_status(
        &mut self,
        label: Option<&str>,
        status: &StatusQueryOutput,
    ) -> Result<()> {
        match self {
            Self::Display(display) => display.status_output(label, status),
            Self::Json(pump) => {
                let payload = status_contract::Output {
                    status,
                    remote: pump.remote.as_ref(),
                }
                .to_json();
                pump.write(&AttachEvent::Status {
                    label: label.map(str::to_owned),
                    status: payload,
                })
            }
        }
    }

    pub(super) fn emit_speed(&mut self, traffic: Option<SessionTrafficStats>) -> Result<()> {
        match self {
            Self::Display(display) => display.toggle_speed(traffic),
            Self::Json(pump) => {
                let message = match traffic {
                    Some(stats) => format!(
                        "{:.1}KB/s(↑{:.1}KB/s ↓{:.1}KB/s)",
                        (stats.sent.current_100ms + stats.received.current_100ms) / 1000.0,
                        stats.sent.current_100ms / 1000.0,
                        stats.received.current_100ms / 1000.0,
                    ),
                    None => "Speed unavailable (no messaging Session)".to_owned(),
                };
                pump.write(&AttachEvent::Notice {
                    source: "speed".to_owned(),
                    message,
                })
            }
        }
    }

    pub(super) fn emit_debug(&mut self, args: &str) -> Result<()> {
        match self {
            Self::Display(display) => display.debug_command(args),
            Self::Json(pump) => pump.write(&AttachEvent::Notice {
                source: "debug".to_owned(),
                message: "display debug variables are only available in TUI/Console mode"
                    .to_owned(),
            }),
        }
    }

    pub(super) fn emit_notice(&mut self, source: &str, message: &str) -> Result<()> {
        match self {
            Self::Display(display) => display.notice(source, message),
            Self::Json(pump) => pump.write(&AttachEvent::Notice {
                source: source.to_owned(),
                message: message.to_owned(),
            }),
        }
    }

    pub(super) fn emit_error(&mut self, source: &str, error: &anyhow::Error) -> Result<()> {
        match self {
            Self::Display(display) => display.error(source, error),
            Self::Json(pump) => pump.write(&AttachEvent::Error {
                source: source.to_owned(),
                error: diagnostics::to_error_json(error),
            }),
        }
    }

    pub(super) fn emit_exited(&mut self, active: &ActiveWatch, exit: &ExitReason) -> Result<()> {
        match self {
            Self::Display(display) => display.exited(exit),
            Self::Json(pump) => {
                pump.finish_logs()?;
                pump.write(&AttachEvent::Exit {
                    run_id: active.reference.run_id.clone(),
                    domain: active.domain.stable_label().to_owned(),
                    route: active.focus.route_path().map(|path| path.join("/")),
                    exit: exit.to_json(),
                })
            }
        }
    }

    pub(super) fn emit_detached(&mut self, active: &ActiveWatch) -> Result<()> {
        match self {
            Self::Display(_) => Ok(()),
            Self::Json(pump) => {
                pump.finish_logs()?;
                pump.write(&AttachEvent::Detached {
                    run_id: active.reference.run_id.clone(),
                    domain: active.domain.stable_label().to_owned(),
                    route: active.focus.route_path().map(|path| path.join("/")),
                })
            }
        }
    }
}

/// Pure NDJSON event pump for `attach --json` and foreground `launch --json`.
///
/// Maintains per-source [`LogLineFramer`] state and deduplicates periodic status heartbeats so
/// `state` events fire only when lifecycle state or command channel actually changes.
pub(super) struct JsonEventPump {
    framer: LogLineFramer,
    last_state: Option<(State, RuntimeChannel)>,
    remote: Option<RemoteInfo>,
}

impl JsonEventPump {
    fn new(remote: Option<RemoteInfo>) -> Self {
        Self {
            framer: LogLineFramer::default(),
            last_state: None,
            remote,
        }
    }

    fn emit_focus(&mut self, active: &ActiveWatch) -> Result<()> {
        let (channel, actual_channel) = channel_labels(active.channel);
        self.last_state = Some((active.state.clone(), active.channel));
        self.write(&AttachEvent::Focus {
            run_id: active.reference.run_id.clone(),
            domain: active.domain.stable_label().to_owned(),
            server: active.reference.server.to_string_lossy().into_owned(),
            route: active.focus.route_path().map(|path| path.join("/")),
            channel,
            actual_channel,
            state: active.state.to_json(),
        })
    }

    fn emit_state_if_changed(&mut self, active: &ActiveWatch) -> Result<()> {
        if let Some((prev_state, prev_channel)) = &self.last_state
            && *prev_channel == active.channel
            && same_state_ignoring_countdown(prev_state, &active.state)
        {
            return Ok(());
        }
        self.last_state = Some((active.state.clone(), active.channel));
        let (channel, actual_channel) = channel_labels(active.channel);
        self.write(&AttachEvent::State {
            run_id: active.reference.run_id.clone(),
            channel,
            actual_channel,
            state: active.state.to_json(),
        })
    }

    fn push_log_chunk(&mut self, source: Source, seq: u64, bytes: &[u8]) -> Result<()> {
        self.framer.push(source, seq, bytes, &mut write_log_entry)
    }

    fn finish_source(&mut self, source: Source) -> Result<()> {
        self.framer.finish_source(source, &mut write_log_entry)
    }

    fn finish_logs(&mut self) -> Result<()> {
        self.framer.finish_all(&mut write_log_entry)
    }

    fn write(&self, event: &AttachEvent) -> Result<()> {
        let mut stdout = io::stdout().lock();
        attach::write_event(&mut stdout, event)?;
        Ok(())
    }
}

fn write_log_entry(entry: LogEntry) -> Result<()> {
    let mut stdout = io::stdout().lock();
    attach::write_event(&mut stdout, &AttachEvent::Log(entry))?;
    Ok(())
}

/// Compares two lifecycle states while treating countdown `remaining_ms` ticks inside the same
/// `State::Restarting` attempt as unchanged so heartbeats do not spam duplicate `state` events.
fn same_state_ignoring_countdown(left: &State, right: &State) -> bool {
    match (left, right) {
        (
            State::Restarting {
                previous_exit: l_exit,
                rule: l_rule,
                attempt: l_attempt,
                delay_ms: l_delay,
                ..
            },
            State::Restarting {
                previous_exit: r_exit,
                rule: r_rule,
                attempt: r_attempt,
                delay_ms: r_delay,
                ..
            },
        ) => l_exit == r_exit && l_rule == r_rule && l_attempt == r_attempt && l_delay == r_delay,
        _ => left == right,
    }
}
