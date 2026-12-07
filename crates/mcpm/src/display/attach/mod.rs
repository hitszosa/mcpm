//! Inline/Console/Raw attach output; Minecraft prefix coloring is exclusively frontend presentation.

use crate::{
    display::console::ConsoleWriter,
    logging,
    server::RemoteInfo,
    terminal,
    theme::widgets::{loader as loader_style, style},
};
use anyhow::Result;
use chrono::Local;
use indicatif::{MultiProgress, ProgressBar, ProgressDrawTarget, ProgressStyle};
use kacco::{
    operations::{
        shim::{
            Channel, CommandOutcome, CommandResult, CrashReportType, DetectedCrashReport,
            ExitReason, FullStatusOutput, LaunchExit, NodeStage, RconStatus, RuntimeChannel,
            RuntimeState, ServerStage, Source, State,
        },
        status::StatusQueryOutput,
    },
    workspace::HostDomain,
};
use kacco_exec::messaging::SessionTrafficStats;
use kacco_rich::Role;
use ratatui::text::{Line, Span};
use std::{
    borrow::Cow,
    io::{self, Write},
    sync::{Arc, RwLock},
    time::Instant,
};

use crate::display::server::{format_exit, log, text};
use text::sanitize_field;

mod cards;
mod debug;
mod inline;
mod speed;
mod suggestions;
pub(crate) use inline::modifier_name;
pub(crate) use suggestions::{MAX_INPUT_BYTES, ValidityPolicy, help_page_count};

pub(crate) use suggestions::cluster::RoutePreference;

/// Argument syntax flavor attached to a registered `@` built-in command hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BuiltinSyntax {
    /// Strict zero-argument built-in command (`@detach`, `@stop`, `@kill`, `@speed`, server `@status`).
    NoArgs,
    /// Frontend `@debug` syntax backed by [`debug::VARIABLES`].
    Debug,
    /// Optional cluster target (`root`, `/`, or subserver): `@status [target]`, `@stop [target]`,
    /// `@kill [target]`.
    OptionalTarget(RoutePreference),
    /// Required cluster target (`root`, `/`, or subserver): `@launch <target>`, `@switch <target>`.
    RequiredTarget(RoutePreference),
}

/// Hint registration descriptor for one frontend `@` built-in command.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BuiltinHint {
    pub name: &'static str,
    pub description: &'static str,
    pub validity: ValidityPolicy,
    pub syntax: BuiltinSyntax,
}

struct ConsoleRestartBar {
    bar: ProgressBar,
    _logs: logging::ProgressGuard,
}

impl ConsoleRestartBar {
    fn new(delay_ms: u64) -> Self {
        let multi = MultiProgress::with_draw_target(ProgressDrawTarget::stderr_with_hz(20));
        let bar = multi.add(ProgressBar::new(delay_ms.max(1)));
        bar.set_style(
            ProgressStyle::with_template(&crate::theme::progress_template(
                "  [{wide_bar}] {msg}",
            ))
            .expect("restart progress template must be valid")
            .progress_chars("█▉▊▋▌▍▎▏ "),
        );
        let logs = logging::attach_progress(Some(multi));
        Self { bar, _logs: logs }
    }
}

impl Drop for ConsoleRestartBar {
    fn drop(&mut self) {
        self.bar.finish_and_clear();
    }
}

struct RestartCountdown {
    attempt: u32,
    rule: String,
    delay_ms: u64,
    initial_remaining_ms: u64,
    anchored_at: Instant,
    console_bar: Option<ConsoleRestartBar>,
}

impl RestartCountdown {
    fn new(
        attempt: u32,
        rule: String,
        delay_ms: u64,
        remaining_ms: u64,
        console_bar: Option<ConsoleRestartBar>,
    ) -> Self {
        Self {
            attempt,
            rule,
            delay_ms,
            initial_remaining_ms: remaining_ms.min(delay_ms),
            anchored_at: Instant::now(),
            console_bar,
        }
    }

    fn remaining_ms(&self) -> u64 {
        let since_anchor = u64::try_from(self.anchored_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.initial_remaining_ms.saturating_sub(since_anchor)
    }

    fn elapsed_ms(&self) -> u64 {
        self.delay_ms.saturating_sub(self.remaining_ms())
    }

    fn ratio(&self) -> f64 {
        if self.delay_ms == 0 {
            1.0
        } else {
            (self.elapsed_ms() as f64 / self.delay_ms as f64).clamp(0.0, 1.0)
        }
    }

    fn remaining_secs(&self) -> u64 {
        self.remaining_ms().div_ceil(1_000)
    }

    fn countdown_label(&self) -> String {
        format!("Restarting in {}s", self.remaining_secs())
    }

    fn update_console_bar(&self) {
        if let Some(console) = &self.console_bar {
            let pos = if self.delay_ms == 0 {
                1
            } else {
                self.elapsed_ms().min(self.delay_ms)
            };
            console.bar.set_position(pos);
            console.bar.set_message(self.countdown_label());
        }
    }
}

/// Result of checking a command's recommendation validity before submission.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SendDecision {
    /// Safe to send immediately (either recommended valid or confirmed within the confirmation window).
    Send,
    /// First attempt for a command currently flagged as not recommended; hold submission.
    NeedsConfirmation { reason: String, window_secs: u64 },
}

/// Tracks the double-submit confirmation window for non-recommended commands.
#[derive(Default)]
struct SendConfirmGuard {
    pending: Option<PendingConfirmation>,
}

impl SendConfirmGuard {
    fn evaluate(
        &mut self,
        text: &str,
        policy: ValidityPolicy,
        readiness: suggestions::RuntimeReadiness,
        now: Instant,
    ) -> SendDecision {
        match policy.evaluate(readiness) {
            suggestions::Recommendation::Valid => {
                self.pending = None;
                SendDecision::Send
            }
            suggestions::Recommendation::Invalid { reason } => {
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.text == text && now < pending.deadline)
                {
                    self.pending = None;
                    SendDecision::Send
                } else {
                    let message = reason.clone().into_owned();
                    let confirm_window = crate::config::get().server.attach.confirm_window;
                    let window_secs = confirm_window.as_millis().div_ceil(1_000).max(1) as u64;
                    self.pending = Some(PendingConfirmation {
                        text: text.to_owned(),
                        policy,
                        reason,
                        deadline: now + confirm_window,
                    });
                    SendDecision::NeedsConfirmation {
                        reason: message,
                        window_secs,
                    }
                }
            }
        }
    }

    fn clear(&mut self) {
        self.pending = None;
    }

    fn refresh(&mut self, now: Instant, readiness: suggestions::RuntimeReadiness) {
        let Some(pending) = &mut self.pending else {
            return;
        };
        if now >= pending.deadline {
            self.pending = None;
            return;
        }
        match pending.policy.evaluate(readiness) {
            suggestions::Recommendation::Valid => self.pending = None,
            suggestions::Recommendation::Invalid { reason } => pending.reason = reason,
        }
    }

    fn view(&self, now: Instant) -> Option<suggestions::render::ConfirmationInfo<'_>> {
        let pending = self.pending.as_ref()?;
        let remaining = pending.deadline.checked_duration_since(now)?;
        if remaining.is_zero() {
            return None;
        }
        Some(suggestions::render::ConfirmationInfo {
            reason: pending.reason.as_ref(),
            remaining_secs: remaining.as_millis().div_ceil(1_000) as u64,
        })
    }
}

struct PendingConfirmation {
    text: String,
    policy: ValidityPolicy,
    reason: Cow<'static, str>,
    deadline: Instant,
}

struct ClusterStatusSnapshot {
    root: StatusQueryOutput,
    focused: Option<FullStatusOutput>,
    updated_at: String,
}

/// One inline terminal owner; all asynchronous terminal diagnostics are routed through its Channel.
pub(crate) struct Display {
    screen: Option<inline::Screen>,
    raw: bool,
    streams: [text::Stream; 3],
    formatting: [log::Formatting; 3],
    stderr_start: bool,
    draft: String,
    cursor: usize,
    pub state: State,
    pub channel: RuntimeChannel,
    remote: Option<RemoteInfo>,
    cluster_status: Option<ClusterStatusSnapshot>,
    active_route: Option<Vec<String>>,
    cluster_session: bool,
    cluster_routes: suggestions::cluster::ClusterRoutes,
    restart_countdown: Option<RestartCountdown>,
    suggestions: suggestions::SuggestionEngine,
    confirm: SendConfirmGuard,
    speed_full: bool,
    debug: debug::DebugVariables,
    pub diagnostics: tokio::sync::mpsc::Receiver<(Vec<u8>, usize)>,
    // Dropped after screen restoration, so terminal diagnostics cannot overwrite a live input area.
    _console: Option<logging::ConsoleChannelGuard>,
}
impl Display {
    pub fn new(
        no_ui: bool,
        height: u16,
        state: State,
        channel: RuntimeChannel,
        remote: Option<RemoteInfo>,
        traffic: Option<SessionTrafficStats>,
    ) -> Result<Self> {
        let tui =
            !no_ui && terminal::stdout_is_tty() && terminal::stderr_is_tty() && !console::is_dumb();
        let (guard, diagnostics) = if tui {
            let (guard, receiver) = logging::redirect_console();
            (Some(guard), receiver)
        } else {
            let (_, receiver) = tokio::sync::mpsc::channel(1);
            (None, receiver)
        };
        Ok(Self {
            screen: if tui {
                Some(inline::Screen::new(height, speed::lines(traffic, false))?)
            } else {
                None
            },
            raw: !terminal::stdout_is_tty(),
            streams: Default::default(),
            formatting: Default::default(),
            stderr_start: true,
            draft: String::new(),
            cursor: 0,
            restart_countdown: None,
            state,
            channel,
            remote,
            cluster_status: None,
            active_route: None,
            cluster_session: false,
            cluster_routes: Arc::new(RwLock::new(Vec::new())),
            suggestions: match channel.domain() {
                HostDomain::Server => {
                    suggestions::SuggestionEngine::new(suggestions::minecraft::MinecraftDialect)
                }
                HostDomain::Node => {
                    suggestions::SuggestionEngine::new(suggestions::velocity::VelocityDialect)
                }
            },
            confirm: SendConfirmGuard::default(),
            speed_full: false,
            debug: debug::DebugVariables::default(),
            diagnostics,
            _console: guard,
        })
    }
    fn effective_runtime(&self) -> RuntimeState {
        effective_runtime(&self.state, self.channel.domain())
    }
    fn effective_readiness(&self) -> suggestions::RuntimeReadiness {
        suggestions::RuntimeReadiness::new(
            self.effective_runtime(),
            matches!(self.state, State::Restarting { .. }),
        )
    }
    pub fn set_state(&mut self, state: State) {
        if !matches!(state, State::Restarting { .. }) {
            self.restart_countdown = None;
        }
        self.state = state;
        self.expire_confirmation();
    }
    pub fn set_cluster_status(
        &mut self,
        root_status: StatusQueryOutput,
        focused_status: Option<FullStatusOutput>,
    ) {
        let mut routes = root_route_entries(&root_status);
        if let StatusQueryOutput::Cluster(cluster) = &root_status {
            routes.extend(crate::display::node::graph::route_entries(&cluster.graph));
        }
        *self
            .cluster_routes
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = routes;
        let updated_at = Local::now().format("%H:%M:%S").to_string();
        self.cluster_status = Some(ClusterStatusSnapshot {
            root: root_status,
            focused: focused_status,
            updated_at,
        });
    }
    pub fn set_focus(
        &mut self,
        state: State,
        channel: RuntimeChannel,
        route_path: Option<Vec<String>>,
        is_cluster_session: bool,
    ) -> Result<()> {
        self.finish_source(Source::Stdout)?;
        self.finish_source(Source::Stderr)?;
        self.streams[0] = Default::default();
        self.streams[1] = Default::default();
        self.formatting[0] = Default::default();
        self.formatting[1] = Default::default();
        self.restart_countdown = None;
        self.confirm.clear();
        self.state = state;
        self.channel = channel;
        self.active_route = route_path;
        self.cluster_session = is_cluster_session;
        if let Some(snapshot) = &mut self.cluster_status {
            snapshot.focused = None;
        }
        match channel.domain() {
            HostDomain::Server => {
                self.suggestions
                    .set_dialect(suggestions::minecraft::MinecraftDialect);
            }
            HostDomain::Node => {
                self.suggestions
                    .set_dialect(suggestions::velocity::VelocityDialect);
            }
        }
        let input_context = if is_cluster_session {
            Some(match &self.active_route {
                Some(path) if !path.is_empty() => format!("@{}", path.join("/")),
                _ => "Root".to_owned(),
            })
        } else {
            None
        };
        self.suggestions.set_input_context(input_context);
        Ok(())
    }
    pub fn is_tui(&self) -> bool {
        self.screen.is_some()
    }
    pub fn is_raw(&self) -> bool {
        self.raw
    }
    pub fn has_terminal_resized(&self) -> bool {
        self.screen
            .as_ref()
            .is_some_and(inline::Screen::has_terminal_resized)
    }
    pub fn sync_terminal_size(&mut self) -> Result<()> {
        if let Some(screen) = &mut self.screen {
            screen.sync_terminal_size()?;
        }
        Ok(())
    }
    pub fn builtin_hints(&mut self, definitions: impl IntoIterator<Item = BuiltinHint>) {
        let cluster_routes = Arc::clone(&self.cluster_routes);
        self.suggestions
            .register_builtins(definitions.into_iter().map(move |hint| {
                let syntax = match hint.syntax {
                    BuiltinSyntax::NoArgs => suggestions::Syntax::no_args(),
                    BuiltinSyntax::Debug => debug::syntax(),
                    BuiltinSyntax::OptionalTarget(preference) => {
                        suggestions::cluster::optional_target(
                            Arc::clone(&cluster_routes),
                            preference,
                        )
                    }
                    BuiltinSyntax::RequiredTarget(preference) => {
                        suggestions::cluster::required_target(
                            Arc::clone(&cluster_routes),
                            preference,
                        )
                    }
                };
                suggestions::CommandSpec {
                    name: Cow::Borrowed(hint.name),
                    display_prefix: "",
                    description: (!hint.description.is_empty()).then_some(hint.description),
                    syntax,
                    validity: hint.validity,
                    alias: None,
                }
            }));
    }
    pub fn check_send_recommendation(
        &mut self,
        text: &str,
        policy: ValidityPolicy,
    ) -> SendDecision {
        let readiness = self.effective_readiness();
        self.confirm.evaluate(text, policy, readiness, Instant::now())
    }
    pub fn clear_confirmation(&mut self) {
        self.confirm.clear();
    }
    pub fn expire_confirmation(&mut self) {
        self.confirm
            .refresh(Instant::now(), self.effective_readiness());
    }
    pub fn help_result(&mut self, pages: Option<&[String]>) {
        if self.is_tui() && self.channel.domain() == HostDomain::Server {
            let commands = pages.map(suggestions::minecraft::parse_pages);
            self.suggestions.set_dynamic_commands(commands);
        }
    }
    pub fn reset_catalog(&mut self) {
        self.suggestions.reset_dynamic_catalog();
    }
    pub fn draft(&self) -> &str {
        &self.draft
    }
    pub fn insert_char(&mut self, ch: char) {
        if self.draft.len() + ch.len_utf8() <= suggestions::MAX_INPUT_BYTES {
            self.draft.insert(self.cursor, ch);
            self.cursor += ch.len_utf8();
            self.suggestions.reset_selection();
        }
    }
    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            let previous = previous_char_boundary(&self.draft, self.cursor);
            self.draft.drain(previous..self.cursor);
            self.cursor = previous;
            self.suggestions.reset_selection();
        }
    }
    pub fn delete_char(&mut self) {
        if self.cursor < self.draft.len() {
            let next = next_char_boundary(&self.draft, self.cursor);
            self.draft.drain(self.cursor..next);
            self.suggestions.reset_selection();
        }
    }
    pub fn move_cursor_left(&mut self) {
        let next = previous_char_boundary(&self.draft, self.cursor);
        self.set_cursor(next);
    }
    pub fn move_cursor_right(&mut self) {
        let next = next_char_boundary(&self.draft, self.cursor);
        self.set_cursor(next);
    }
    pub fn move_cursor_home(&mut self) {
        self.set_cursor(0);
    }
    pub fn move_cursor_end(&mut self) {
        let end = self.draft.len();
        self.set_cursor(end);
    }
    pub fn set_cursor(&mut self, cursor: usize) {
        let clamped = suggestions::head::clamp_cursor(&self.draft, cursor);
        if clamped != self.cursor {
            self.cursor = clamped;
            self.suggestions.reset_selection();
        }
    }
    pub fn clear_draft(&mut self) {
        self.draft.clear();
        self.cursor = 0;
        self.suggestions.reset_selection();
    }
    pub fn edit_draft_for_history(&mut self, navigate: impl FnOnce(&mut String) -> bool) -> bool {
        if navigate(&mut self.draft) {
            self.cursor = self.draft.len();
            self.suggestions.reset_selection();
            true
        } else {
            false
        }
    }
    pub fn move_suggestion(&mut self, down: bool) {
        let readiness = self.effective_readiness();
        self.suggestions
            .navigate(&self.draft, self.cursor, readiness, down);
    }
    pub fn accept_suggestion(&mut self) {
        let readiness = self.effective_readiness();
        if let Some(cursor) = self
            .suggestions
            .accept(&mut self.draft, self.cursor, readiness)
        {
            self.cursor = cursor;
        }
    }
    pub fn history_divider(&mut self) -> Result<()> {
        if let Some(screen) = &mut self.screen {
            screen.divider()?;
        } else if !self.raw {
            self.suspend_console_bar(|| {
                cards::console_divider(&mut io::stdout().lock(), terminal_width())
            })?;
        }
        Ok(())
    }
    pub fn switch_divider(&mut self, label: &str) -> Result<()> {
        if let Some(screen) = &mut self.screen {
            screen.switch_divider(label)?;
        } else if !self.raw {
            self.suspend_console_bar(|| {
                cards::console_switch_divider(
                    &mut io::stdout().lock(),
                    label,
                    terminal_width(),
                    terminal::stdout_color_enabled(),
                )
            })?;
        } else {
            self.notice("switch", label)?;
        }
        Ok(())
    }
    pub fn status_output(&mut self, label: Option<&str>, status: &StatusQueryOutput) -> Result<()> {
        if self.raw {
            let raw = cards::status_raw_text(status)?;
            let source = match label.filter(|value| !value.is_empty()) {
                Some(value) => format!("status: {}", sanitize_field(value)),
                None => "status".to_owned(),
            };
            return self.notice(&source, &raw);
        }
        let lines = cards::status_card_lines(status, self.remote.as_ref());
        if let Some(screen) = &mut self.screen {
            screen.status_card(label, lines)?;
        } else {
            let mut stderr_start = self.stderr_start;
            self.suspend_console_bar(|| -> io::Result<()> {
                let mut output = io::stderr().lock();
                if !stderr_start {
                    writeln!(output)?;
                    stderr_start = true;
                }
                cards::console_status_card(
                    &mut output,
                    label,
                    lines,
                    terminal_width(),
                    terminal::stderr_color_enabled(),
                )?;
                output.flush()
            })?;
            self.stderr_start = stderr_start;
        }
        Ok(())
    }
    pub fn error(&mut self, source: &str, error: &anyhow::Error) -> Result<()> {
        let (report, error_remote) = crate::diagnostics::capture(error);
        let remote = error_remote || self.remote.is_some();
        let mut lines = crate::display::error::lines(&report, remote);
        while lines.last().is_some_and(|line| line.trim().is_empty()) {
            lines.pop();
        }
        if let Some(screen) = &mut self.screen {
            for raw_line in lines {
                if raw_line.trim().is_empty() {
                    screen.line(Line::default())?;
                } else {
                    screen.line(styled_error_line(source, &raw_line))?;
                }
            }
            return Ok(());
        }
        if self.raw {
            for raw_line in lines {
                if !raw_line.trim().is_empty() {
                    self.notice(source, &raw_line)?;
                }
            }
            return Ok(());
        }
        let mut stderr_start = self.stderr_start;
        self.suspend_console_bar(|| -> io::Result<()> {
            let mut output = io::stderr().lock();
            if !stderr_start {
                writeln!(output)?;
                stderr_start = true;
            }
            crate::display::error::diagnostic(&mut ConsoleWriter::new(&mut output), error, remote)?;
            output.flush()
        })?;
        self.stderr_start = stderr_start;
        Ok(())
    }
    pub fn logs(&mut self, source: Source, bytes: &[u8]) -> Result<()> {
        if self.raw {
            if source == Source::Stdout {
                let mut output = io::stdout().lock();
                output.write_all(bytes)?;
                output.flush()?;
            } else {
                let mut output = io::stderr().lock();
                for segment in bytes.split_inclusive(|byte| *byte == b'\n') {
                    if self.stderr_start {
                        output.write_all(b"[java stderr] ")?;
                    }
                    output.write_all(segment)?;
                    self.stderr_start = segment.ends_with(b"\n");
                }
                output.flush()?;
            }
            return Ok(());
        }
        let index = usize::from(source == Source::Stderr);
        let console_bar = self
            .restart_countdown
            .as_ref()
            .and_then(|countdown| countdown.console_bar.as_ref())
            .map(|console| &console.bar);
        let screen = &mut self.screen;
        let formatting = &mut self.formatting[index];
        let stderr_start = &mut self.stderr_start;
        let underline_content = self.debug.display_content_range;
        let stream = &mut self.streams[index];
        let mut feed = || {
            stream.feed(bytes, |text, first, newline| {
                emit(
                    screen,
                    formatting,
                    stderr_start,
                    index,
                    text,
                    first,
                    newline,
                    underline_content,
                )
            })
        };
        if let Some(bar) = console_bar {
            bar.suspend(feed)
        } else {
            feed()
        }
    }
    pub fn finish_source(&mut self, source: Source) -> Result<()> {
        let index = usize::from(source == Source::Stderr);
        let console_bar = self
            .restart_countdown
            .as_ref()
            .and_then(|countdown| countdown.console_bar.as_ref())
            .map(|console| &console.bar);
        let screen = &mut self.screen;
        let formatting = &mut self.formatting[index];
        let stderr_start = &mut self.stderr_start;
        let underline_content = self.debug.display_content_range;
        let stream = &mut self.streams[index];
        let mut finish = || {
            stream.finish(|text, first, newline| {
                emit(
                    screen,
                    formatting,
                    stderr_start,
                    index,
                    text,
                    first,
                    newline,
                    underline_content,
                )
            })
        };
        if let Some(bar) = console_bar {
            bar.suspend(finish)
        } else {
            finish()
        }
    }
    pub fn diagnostic(&mut self, bytes: &[u8], dropped: usize) -> Result<()> {
        if dropped > 0 {
            self.notice(
                "diagnostics",
                &format!("{dropped} terminal log bytes omitted while output was busy"),
            )?;
        }
        let console_bar = self
            .restart_countdown
            .as_ref()
            .and_then(|countdown| countdown.console_bar.as_ref())
            .map(|console| &console.bar);
        let screen = &mut self.screen;
        let formatting = &mut self.formatting[2];
        let stderr_start = &mut self.stderr_start;
        let stream = &mut self.streams[2];
        let mut feed = || {
            stream.feed(bytes, |text, first, newline| {
                emit(
                    screen,
                    formatting,
                    stderr_start,
                    2,
                    text,
                    first,
                    newline,
                    false,
                )
            })
        };
        if let Some(bar) = console_bar {
            bar.suspend(feed)
        } else {
            feed()
        }
    }
    fn suspend_console_bar<R>(&self, action: impl FnOnce() -> R) -> R {
        if let Some(console) = self
            .restart_countdown
            .as_ref()
            .and_then(|countdown| countdown.console_bar.as_ref())
        {
            console.bar.suspend(action)
        } else {
            action()
        }
    }
    pub fn notice(&mut self, source: &str, message: &str) -> Result<()> {
        let clean = text::clean(message);
        for line in clean.split('\n') {
            if let Some(screen) = &mut self.screen {
                screen.line(Line::from(vec![
                    Span::styled(format!("[{source}] "), style(Role::Muted)),
                    Span::raw(line),
                ]))?;
            } else {
                let mut stderr_start = self.stderr_start;
                self.suspend_console_bar(|| -> io::Result<()> {
                    let mut output = io::stderr().lock();
                    if !stderr_start {
                        writeln!(output)?;
                        stderr_start = true;
                    }
                    writeln!(output, "[{source}] {line}")?;
                    output.flush()
                })?;
                self.stderr_start = stderr_start;
            }
        }
        Ok(())
    }
    pub fn restarting(
        &mut self,
        rule: &str,
        attempt: u32,
        delay_ms: u64,
        remaining_ms: u64,
    ) -> Result<()> {
        let clean_rule = sanitize_field(rule);
        if self.raw {
            let remaining = format_delay_ms(remaining_ms);
            return self.notice(
                "restart",
                &format!(
                    "Restarting in {remaining} (rule: {clean_rule}, attempt #{attempt}); @stop / @kill / Ctrl+C to cancel"
                ),
            );
        }
        if self.screen.is_some() {
            // Inline TUI renders the live Primary-bordered Restart card + smooth Gauge in the viewport.
            self.restart_countdown = Some(RestartCountdown::new(
                attempt,
                clean_rule,
                delay_ms,
                remaining_ms,
                None,
            ));
            return Ok(());
        }
        // Console mode (--no-ui): print the Primary-bordered card, then drive a smooth stderr bar.
        self.restart_countdown = None;
        let lines = restart_info_lines(&clean_rule, delay_ms, true);
        {
            let mut output = io::stderr().lock();
            if !self.stderr_start {
                writeln!(output)?;
                self.stderr_start = true;
            }
            cards::console_restart_report(
                &mut output,
                attempt,
                lines,
                terminal_width(),
                terminal::stderr_color_enabled(),
            )?;
            output.flush()?;
        }
        let bar = terminal::stderr_is_tty().then(|| ConsoleRestartBar::new(delay_ms));
        let countdown = RestartCountdown::new(attempt, clean_rule, delay_ms, remaining_ms, bar);
        countdown.update_console_bar();
        self.restart_countdown = Some(countdown);
        Ok(())
    }
    pub fn restart_started(&mut self, rule: &str, attempt: u32, delay_ms: u64) -> Result<()> {
        self.restart_countdown = None;
        if let Some(screen) = &mut self.screen {
            let clean_rule = sanitize_field(rule);
            let lines = restart_info_lines(&clean_rule, delay_ms, false);
            screen.restart_report(attempt, lines)?;
        }
        Ok(())
    }
    pub fn exited(&mut self, exit: &ExitReason) -> Result<()> {
        self.restart_countdown = None;
        if self.raw {
            let label = format_exit(exit);
            let mut output = io::stderr().lock();
            if !self.stderr_start {
                writeln!(output)?;
                self.stderr_start = true;
            }
            writeln!(output, "[exit] Java terminated: {label}")?;
            output.flush()?;
            return Ok(());
        }
        let (title, role, lines) = exit_report(exit);
        if let Some(screen) = &mut self.screen {
            screen.exit_report(title, role, lines)?;
        } else {
            let mut output = io::stderr().lock();
            if !self.stderr_start {
                writeln!(output)?;
                self.stderr_start = true;
            }
            cards::console_exit_report(
                &mut output,
                title,
                role,
                lines,
                terminal_width(),
                terminal::stderr_color_enabled(),
            )?;
            output.flush()?;
        }
        Ok(())
    }
    pub fn command(
        &mut self,
        command: &str,
        result: &CommandResult,
        other: bool,
        listener_id: &str,
    ) -> Result<()> {
        let name = text::clean(command.split_whitespace().next().unwrap_or_default());
        let origin = if other {
            format!("Executed by another Listener · {listener_id}")
        } else {
            String::new()
        };
        let label = if command == "@kill" {
            "Control"
        } else if result.channel == Channel::Rcon {
            "RCON"
        } else {
            "stdin"
        };
        let mut details = String::new();
        let output = if let Some(output) = &result.output {
            output.as_str()
        } else {
            details.push_str(match result.result {
                CommandOutcome::Sent if command == "@kill" => "Java force-kill requested",
                CommandOutcome::Sent => "sent; command output is in Java stdout",
                CommandOutcome::Completed => "completed",
                CommandOutcome::Unknown => "outcome unknown; command was not replayed",
            });
            if let Some(diagnostic) = &result.diagnostic {
                details.push('\n');
                details.push_str(diagnostic);
            }
            &details
        };
        if self.raw {
            let source = if other {
                format!("{label}: {name} · {origin}")
            } else {
                format!("{label}: {name}")
            };
            self.notice(&source, output)?;
        } else {
            let output = text::clean(output);
            // Render very large responses in bounded standard-widget pages, preserving one frame.
            let mut start = 0;
            loop {
                let mut end = (start + 8192).min(output.len());
                while !output.is_char_boundary(end) {
                    end -= 1;
                }
                let first = start == 0;
                let last = end == output.len();
                if let Some(screen) = &mut self.screen {
                    screen.rcon(label, &name, &origin, &output[start..end], first, last)?;
                } else {
                    self.suspend_console_bar(|| {
                        cards::console_response(
                            &mut io::stderr().lock(),
                            label,
                            &name,
                            &origin,
                            &output[start..end],
                            terminal_width(),
                            terminal::stderr_color_enabled(),
                            first,
                            last,
                        )
                    })?;
                }
                if last {
                    break;
                }
                start = end;
            }
        }
        if result.output.is_some()
            && let Some(diagnostic) = &result.diagnostic
        {
            self.notice("command", diagnostic)?;
        }
        Ok(())
    }
    pub fn toggle_speed(&mut self, traffic: Option<SessionTrafficStats>) -> Result<()> {
        self.speed_full = !self.speed_full;
        if !self.is_tui() {
            for line in speed::lines(traffic, self.speed_full) {
                self.notice("speed", &line.to_string())?;
            }
        }
        Ok(())
    }
    pub fn debug_command(&mut self, args: &str) -> Result<()> {
        let message = self.debug.apply(args);
        self.notice("debug", &message)
    }
    pub fn draw(&mut self, traffic: Option<SessionTrafficStats>) -> Result<()> {
        let now = Instant::now();
        let readiness = self.effective_readiness();
        self.confirm.refresh(now, readiness);
        let Some(screen) = &mut self.screen else {
            if let Some(countdown) = &self.restart_countdown {
                countdown.update_console_bar();
            }
            return Ok(());
        };
        let restart_view = self.restart_countdown.as_ref().map(|countdown| {
            inline::RestartView {
                attempt: countdown.attempt,
                lines: restart_info_lines(&countdown.rule, countdown.delay_ms, true),
                ratio: countdown.ratio(),
                countdown_label: countdown.countdown_label(),
            }
        });
        let status = status_line(&self.state, self.channel);
        let partial = self
            .streams
            .iter()
            .find(|stream| !stream.partial().is_empty())
            .map_or("", text::Stream::partial);
        let confirmation = self.confirm.view(now);
        let frame = self.suggestions.frame(&self.draft, self.cursor, readiness);
        let input = suggestions::render::input(
            &self.draft,
            &frame,
            confirmation.as_ref(),
            inline::modifier_name(),
        );
        let panel = suggestions::render::panel(&frame);
        let node_status = if self.cluster_session || self.channel.domain() == HostDomain::Node {
            self.cluster_status.as_ref().map(|snapshot| {
                let focus = match self.active_route.as_deref() {
                    Some(route) if !route.is_empty() => {
                        let details = snapshot.focused.as_ref().map(|focused| {
                            cards::full_status_styled_lines(focused, self.remote.as_ref())
                        });
                        crate::display::node::dynamic_status::FramedPanelFocus::Child {
                            route,
                            details,
                        }
                    }
                    _ => crate::display::node::dynamic_status::FramedPanelFocus::Root,
                };
                crate::display::node::dynamic_status::framed_panel_content(
                    &snapshot.root,
                    focus,
                    self.remote.as_ref(),
                    &snapshot.updated_at,
                )
            })
        } else {
            None
        };
        screen.draw(inline::DrawFrame {
            draft: &self.draft,
            cursor: self.cursor,
            input_title: input.title,
            input_content: input.content,
            confirming: confirmation.is_some(),
            status,
            partial,
            node_status,
            restart: restart_view,
            suggestions: panel,
            speed: speed::lines(traffic, self.speed_full),
        })?;
        Ok(())
    }
}
impl Drop for Display {
    fn drop(&mut self) {
        self.restart_countdown = None;
        while let Ok((bytes, dropped)) = self.diagnostics.try_recv() {
            let _ = self.diagnostic(&bytes, dropped);
        }
        let _ = self.finish_source(Source::Stdout);
        let _ = self.finish_source(Source::Stderr);
        let screen = &mut self.screen;
        let formatting = &mut self.formatting[2];
        let stderr_start = &mut self.stderr_start;
        let _ = self.streams[2].finish(|text, first, newline| {
            emit(
                screen,
                formatting,
                stderr_start,
                2,
                text,
                first,
                newline,
                false,
            )
        });
    }
}
/// Formats a restarting banner block for inline TUI and Console output.
fn restart_info_lines(rule: &str, delay_ms: u64, waiting: bool) -> Vec<Line<'static>> {
    let field = |label: &str, value: String| {
        Line::from(vec![
            Span::styled(format!("{label}: "), style(Role::Muted)),
            Span::raw(value),
        ])
    };
    let status = if waiting {
        "Waiting before respawning Java (@stop / @kill / Ctrl+C to cancel)"
    } else {
        "Respawning Java"
    };
    vec![
        field("Status", status.into()),
        field("Rule", rule.to_owned()),
        field("Delay", format_delay_ms(delay_ms)),
    ]
}

fn format_delay_ms(delay_ms: u64) -> String {
    if delay_ms == 0 {
        return "0s".into();
    }
    if delay_ms < 1_000 {
        return format!("{delay_ms}ms");
    }
    let secs = delay_ms / 1_000;
    let rem_ms = delay_ms % 1_000;
    if rem_ms == 0 {
        format_seconds(secs)
    } else {
        format!("{secs}.{:03}s", rem_ms)
    }
}

fn format_seconds(total_secs: u64) -> String {
    if total_secs < 60 {
        return format!("{total_secs}s");
    }
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    if mins < 60 {
        return if secs == 0 {
            format!("{mins}m")
        } else {
            format!("{mins}m{secs}s")
        };
    }
    let hours = mins / 60;
    let rem_mins = mins % 60;
    if rem_mins == 0 && secs == 0 {
        format!("{hours}h")
    } else if secs == 0 {
        format!("{hours}h{rem_mins}m")
    } else {
        format!("{hours}h{rem_mins}m{secs}s")
    }
}

fn exit_report(exit: &ExitReason) -> (&'static str, Role, Vec<Line<'static>>) {
    let field = |label: &str, value: String| {
        Line::from(vec![
            Span::styled(format!("{label}: "), style(Role::Muted)),
            Span::raw(value),
        ])
    };
    match exit {
        ExitReason::Exited => (
            "Exited",
            Role::Success,
            vec![
                field("Status", "Java exited cleanly".into()),
                field("Exit code", "0".into()),
            ],
        ),
        ExitReason::KilledByKacco { exit: launch_exit } => {
            let mut lines = vec![field("Status", "Java was force-killed by kacco".into())];
            match launch_exit {
                LaunchExit::Signal(ExitReason::SIGKILL) => {
                    lines.push(field(
                        "Signal",
                        format!(
                            "SIGKILL ({}) · Exit code {}",
                            ExitReason::SIGKILL,
                            exit.shell_code()
                        ),
                    ));
                }
                LaunchExit::Signal(signal) => {
                    lines.push(field(
                        "Signal",
                        format!("{signal} · Exit code {}", exit.shell_code()),
                    ));
                }
                LaunchExit::Code(code) => {
                    lines.push(field("Exit code", code.to_string()));
                }
            }
            ("Killed by kacco", Role::Warning, lines)
        }
        ExitReason::KilledByUser => (
            "Killed by user",
            Role::Warning,
            vec![
                field("Status", "Java was terminated externally (SIGKILL)".into()),
                field("Exit code", exit.shell_code().to_string()),
            ],
        ),
        ExitReason::Crashed {
            code,
            crash_reports,
        } => {
            let title = if crash_reports.iter().any(DetectedCrashReport::is_watchdog) {
                "Crashed (Watchdog)"
            } else {
                "Crashed"
            };
            let mut lines = vec![
                field("Status", "Java crashed unexpectedly".into()),
                field("Exit code", code.to_string()),
            ];
            let multiple = crash_reports.len() > 1;
            for (index, report) in crash_reports.iter().enumerate() {
                let report_label = if multiple {
                    format!("Crash report #{}", index + 1)
                } else {
                    "Crash report".into()
                };
                match &report.analysis {
                    Ok(analysis) => {
                        let crash_type = match analysis.report_type {
                            CrashReportType::Watchdog => "Watchdog",
                            CrashReportType::Others => "Others",
                            CrashReportType::Unknown => "Unknown",
                        };
                        if multiple {
                            lines.push(field(&report_label, sanitize_field(&report.path)));
                            lines.push(field("  Type", crash_type.into()));
                            if let Some(desc) = &analysis.desc {
                                lines.push(field("  Description", sanitize_field(desc)));
                            }
                        } else {
                            lines.push(field("Crash type", crash_type.into()));
                            if let Some(desc) = &analysis.desc {
                                lines.push(field("Description", sanitize_field(desc)));
                            }
                            lines.push(field(&report_label, sanitize_field(&report.path)));
                        }
                    }
                    Err(error) => {
                        let (heading, indent) = if multiple {
                            ("  Analysis:", "    ")
                        } else {
                            ("Crash report analysis:", "  ")
                        };
                        lines.push(field(&report_label, sanitize_field(&report.path)));
                        lines.push(Line::from(Span::styled(heading, style(Role::Muted))));
                        for line in crate::display::error::lines(error, false) {
                            lines.push(Line::from(Span::raw(format!(
                                "{indent}{}",
                                sanitize_field(&line)
                            ))));
                        }
                    }
                }
            }
            (title, Role::Danger, lines)
        }
    }
}

fn effective_runtime(state: &State, domain: HostDomain) -> RuntimeState {
    if let Some(runtime) = state.runtime() {
        return runtime;
    }
    match domain {
        HostDomain::Server => RuntimeState::Server {
            stage: match state {
                State::Killing => ServerStage::Stopping,
                State::Restarting { .. } | State::Exited { .. } => ServerStage::Exited,
                State::Running { .. } | State::Stopping { .. } => unreachable!(),
            },
            rcon: RconStatus::Unknown,
        },
        HostDomain::Node => RuntimeState::Node {
            stage: match state {
                State::Killing => NodeStage::Stopping,
                State::Restarting { .. } | State::Exited { .. } => NodeStage::Exited,
                State::Running { .. } | State::Stopping { .. } => unreachable!(),
            },
        },
    }
}

fn runtime_stage_badge(runtime: RuntimeState) -> (String, Role) {
    match runtime {
        RuntimeState::Server { stage, .. } => match stage {
            ServerStage::StartingOrUnknown => ("Starting".to_owned(), Role::Primary),
            ServerStage::GeneratingChunks(progress) => {
                (format!("Generating {progress}%"), Role::Primary)
            }
            ServerStage::Done => ("Done".to_owned(), Role::Success),
            ServerStage::Stopping => ("Stopping".to_owned(), Role::Warning),
            ServerStage::Exited => ("Exited".to_owned(), Role::Muted),
        },
        RuntimeState::Node { stage } => match stage {
            NodeStage::Starting => ("Starting".to_owned(), Role::Primary),
            NodeStage::Done => ("Done".to_owned(), Role::Success),
            NodeStage::Stopping => ("Stopping".to_owned(), Role::Warning),
            NodeStage::Exited => ("Exited".to_owned(), Role::Muted),
        },
    }
}

fn status_line(state: &State, channel: RuntimeChannel) -> Line<'static> {
    let runtime = effective_runtime(state, channel.domain());
    let (stage_label, stage_role) = runtime_stage_badge(runtime);
    match channel {
        RuntimeChannel::Node => match state {
            State::Restarting { attempt, .. } => Line::from(vec![
                Span::styled("Java Restarting · ", style(Role::Muted)),
                Span::styled("Velocity", loader_style("velocity")),
                Span::styled(" ", style(Role::Muted)),
                Span::styled(stage_label, style(stage_role)),
                Span::styled(
                    format!(
                        " · attempt #{attempt} · @stop / @kill / Ctrl+C: cancel · @detach / Ctrl+D: detach"
                    ),
                    style(Role::Muted),
                ),
            ]),
            State::Running { .. }
            | State::Stopping { .. }
            | State::Killing
            | State::Exited { .. } => Line::from(vec![
                Span::styled(format!("Java {} · ", state.label()), style(Role::Muted)),
                Span::styled("Velocity", loader_style("velocity")),
                Span::styled(" ", style(Role::Muted)),
                Span::styled(stage_label, style(stage_role)),
                Span::styled(
                    " · stdin · @detach / Ctrl+D: detach · Ctrl+C: shutdown / kill",
                    style(Role::Muted),
                ),
            ]),
        },
        RuntimeChannel::Server { actual, .. } => match state {
            State::Restarting { attempt, .. } => Line::from(vec![
                Span::styled("Java Restarting · Server ", style(Role::Muted)),
                Span::styled(stage_label, style(stage_role)),
                Span::styled(
                    format!(
                        " · attempt #{attempt} · @stop / @kill / Ctrl+C: cancel · @detach / Ctrl+D: detach"
                    ),
                    style(Role::Muted),
                ),
            ]),
            State::Running {
                runtime: RuntimeState::Server { rcon, .. },
            }
            | State::Stopping {
                runtime: RuntimeState::Server { rcon, .. },
            } => {
                let (rcon_label, rcon_role) = match rcon {
                    RconStatus::Unavailable => ("Unavailable", Role::Muted),
                    RconStatus::Unknown => ("Unknown", Role::Primary),
                    RconStatus::Connected => ("Connected", Role::Success),
                };
                Line::from(vec![
                    Span::styled(
                        format!("Java {} · Server ", state.label()),
                        style(Role::Muted),
                    ),
                    Span::styled(stage_label, style(stage_role)),
                    Span::styled(" · RCON ", style(Role::Muted)),
                    Span::styled(rcon_label, style(rcon_role)),
                    Span::styled(
                        format!(
                            " · {actual:?} · @detach / Ctrl+D: detach · Ctrl+C: stop / kill"
                        ),
                        style(Role::Muted),
                    ),
                ])
            }
            State::Running {
                runtime: RuntimeState::Node { .. },
            }
            | State::Stopping {
                runtime: RuntimeState::Node { .. },
            }
            | State::Killing
            | State::Exited { .. } => Line::from(vec![
                Span::styled(
                    format!("Java {} · Server ", state.label()),
                    style(Role::Muted),
                ),
                Span::styled(stage_label, style(stage_role)),
                Span::styled(
                    format!(
                        " · {actual:?} · @detach / Ctrl+D: detach · Ctrl+C: stop / kill"
                    ),
                    style(Role::Muted),
                ),
            ]),
        },
    }
}

fn previous_char_boundary(text: &str, cursor: usize) -> usize {
    text[..cursor]
        .char_indices()
        .next_back()
        .map_or(0, |(index, _)| index)
}

fn next_char_boundary(text: &str, cursor: usize) -> usize {
    text[cursor..]
        .chars()
        .next()
        .map_or(cursor, |ch| cursor + ch.len_utf8())
}

fn terminal_width() -> u16 {
    crossterm::terminal::size().map_or(80, |(width, _)| width.max(3))
}
#[allow(clippy::too_many_arguments)]
fn emit(
    screen: &mut Option<inline::Screen>,
    formatting: &mut log::Formatting,
    stderr_start: &mut bool,
    origin: usize,
    text: &str,
    first: bool,
    newline: bool,
    underline_content: bool,
) -> Result<()> {
    let fragment = formatting.fragment(text, first && origin < 2, newline);
    if let Some(screen) = screen {
        let mut line = log::line(text, &fragment, underline_content);
        if origin == 1 && first {
            line.spans
                .insert(0, Span::styled("[java stderr] ", style(Role::Muted)));
        }
        screen.line(line)?;
    } else if origin == 0 {
        let mut output = io::stdout().lock();
        log::write(
            &mut output,
            text,
            &fragment,
            terminal::stdout_color_enabled(),
            underline_content,
        )?;
        if newline {
            writeln!(output)?;
        }
        output.flush()?;
    } else {
        let mut output = io::stderr().lock();
        if origin == 1 && first {
            output.write_all(b"[java stderr] ")?;
        }
        log::write(
            &mut output,
            text,
            &fragment,
            terminal::stderr_color_enabled(),
            underline_content,
        )?;
        if newline {
            writeln!(output)?;
        }
        *stderr_start = newline;
        output.flush()?;
    }
    Ok(())
}

fn root_route_entries(
    status: &StatusQueryOutput,
) -> Vec<crate::display::node::graph::ClusterRouteEntry> {
    let root = match status {
        StatusQueryOutput::Single(single) => single,
        StatusQueryOutput::Cluster(cluster) => &cluster.root,
    };
    let (active, state_desc) = match root {
        FullStatusOutput::NoManagedRun { .. } => (false, "No managed run".to_owned()),
        FullStatusOutput::Managed(full) => {
            let state = &full.snapshot.state;
            let active = !state.is_exited();
            let desc = match state {
                State::Running {
                    runtime: RuntimeState::Node { stage },
                }
                | State::Stopping {
                    runtime: RuntimeState::Node { stage },
                } => {
                    let stage_label = match stage {
                        NodeStage::Starting => "Starting",
                        NodeStage::Done => "Done",
                        NodeStage::Stopping => "Stopping",
                        NodeStage::Exited => "Exited",
                    };
                    format!("{} · {stage_label}", state.label())
                }
                _ => state.label().to_owned(),
            };
            (active, desc)
        }
    };
    vec![
        crate::display::node::graph::ClusterRouteEntry {
            route: "root".to_owned(),
            description: format!("[Velocity] {state_desc} (alias: /)"),
            active,
        },
        crate::display::node::graph::ClusterRouteEntry {
            route: "/".to_owned(),
            description: format!("Root · [Velocity] {state_desc}"),
            active,
        },
    ]
}

fn styled_error_line(source: &str, raw_line: &str) -> Line<'static> {
    let clean = text::clean(raw_line);
    let trimmed = clean.trim_start_matches(' ');
    let indent_len = clean.len() - trimmed.len();
    let mut spans = vec![Span::styled(format!("[{source}] "), style(Role::Muted))];
    if indent_len > 0 {
        spans.push(Span::raw(clean[..indent_len].to_owned()));
    }
    for label in ["remote error:", "error:", "caused by:", "and:"] {
        if let Some(rest) = trimmed.strip_prefix(label) {
            spans.push(Span::styled(label, style(Role::Danger)));
            if !rest.is_empty() {
                spans.push(Span::raw(rest.to_owned()));
            }
            return Line::from(spans);
        }
    }
    if let Some(rest) = trimmed.strip_prefix("Tip:") {
        spans.push(Span::styled("Tip:", style(Role::Primary)));
        if !rest.is_empty() {
            spans.push(Span::raw(rest.to_owned()));
        }
        return Line::from(spans);
    }
    if !trimmed.is_empty() {
        spans.push(Span::raw(trimmed.to_owned()));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn confirm_guard_requires_uninterrupted_double_submit_within_window() {
        let server_readiness = |stage: ServerStage, restarting: bool| {
            suggestions::RuntimeReadiness::new(
                RuntimeState::Server {
                    stage,
                    rcon: RconStatus::Unknown,
                },
                restarting,
            )
        };
        let mut guard = SendConfirmGuard::default();
        let t0 = Instant::now();
        let starting = server_readiness(ServerStage::StartingOrUnknown, false);

        // First attempt holds submission and exposes a countdown view.
        assert!(matches!(
            guard.evaluate("list", ValidityPolicy::RequiresDone, starting, t0),
            SendDecision::NeedsConfirmation { .. }
        ));
        assert_eq!(guard.view(t0).unwrap().remaining_secs, 3);
        assert_eq!(
            guard.view(t0 + Duration::from_millis(2_100)).unwrap().remaining_secs,
            1
        );

        // Second identical attempt within 3s succeeds and clears the prompt.
        assert_eq!(
            guard.evaluate(
                "list",
                ValidityPolicy::RequiresDone,
                starting,
                t0 + Duration::from_secs(2)
            ),
            SendDecision::Send
        );
        assert!(guard.view(t0 + Duration::from_secs(2)).is_none());

        // Expiration past 3s resets to a fresh first attempt.
        assert!(matches!(
            guard.evaluate("@stop", ValidityPolicy::RequiresDoneOrRestarting, starting, t0),
            SendDecision::NeedsConfirmation { .. }
        ));
        assert!(guard.view(t0 + Duration::from_secs(3)).is_none());
        assert!(matches!(
            guard.evaluate(
                "@stop",
                ValidityPolicy::RequiresDoneOrRestarting,
                starting,
                t0 + Duration::from_secs(3)
            ),
            SendDecision::NeedsConfirmation { .. }
        ));

        // During State::Restarting, @stop (RequiresDoneOrRestarting) sends without confirmation.
        let restarting = server_readiness(ServerStage::Exited, true);
        assert_eq!(
            guard.evaluate(
                "@stop",
                ValidityPolicy::RequiresDoneOrRestarting,
                restarting,
                t0 + Duration::from_secs(3)
            ),
            SendDecision::Send
        );

        // Other input clears the pending confirmation immediately.
        guard.clear();
        assert!(guard.view(t0 + Duration::from_secs(3)).is_none());

        // Transitioning to ServerStage::Done clears pending confirmation and sends immediately.
        assert!(matches!(
            guard.evaluate("say hi", ValidityPolicy::RequiresDone, starting, t0),
            SendDecision::NeedsConfirmation { .. }
        ));
        guard.refresh(
            t0 + Duration::from_secs(1),
            server_readiness(ServerStage::GeneratingChunks(55), false),
        );
        assert!(
            guard
                .view(t0 + Duration::from_secs(1))
                .unwrap()
                .reason
                .contains("55%")
        );
        guard.refresh(
            t0 + Duration::from_secs(1),
            server_readiness(ServerStage::Done, false),
        );
        assert!(guard.view(t0 + Duration::from_secs(1)).is_none());
        assert_eq!(
            guard.evaluate(
                "say hi",
                ValidityPolicy::RequiresDone,
                server_readiness(ServerStage::Done, false),
                t0 + Duration::from_secs(1),
            ),
            SendDecision::Send
        );
    }
}
