//! In-place borderless inline TUI, Console stream, Raw TSV stream, and framed `attach` panel
//! builder for dynamic Velocity status.
//!
//! - `mcpm [node] status -d` renders the exact borderless `mcpm status` layout refreshed
//!   in-place inside an auto-sized inline viewport (capped at half screen with scrolling when
//!   the cluster tree overflows, never entering the alternate screen).
//! - Velocity `mcpm [node] attach` (and default Velocity `launch`) reuses
//!   [`framed_panel_content`] to render a bordered dynamic status panel between live logs and
//!   the command input box.

use std::{
    future::Future,
    io::{self, Write},
    ops::Range,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use anyhow::Result;
use chrono::Local;
use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    queue,
    terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate},
};
use kacco::operations::{
    shim::{FullStatusOutput, ShimRef, State},
    status::StatusQueryOutput,
};
use kacco_rich::Role;
use ratatui::{
    Frame, Terminal, TerminalOptions, Viewport,
    backend::{Backend, ClearType, CrosstermBackend, WindowSize},
    buffer::Cell,
    layout::{Constraint, Layout, Position, Size},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use tokio::sync::mpsc;

use super::{graph, status, to_tui_lines};
use crate::{
    display::style::{OutputStyle, text},
    server::RemoteInfo,
    theme::widgets::style as tui_style,
};

/// Shared configuration passed to dynamic Velocity status renderers.
pub(crate) struct DynamicStatusContext<'a> {
    pub(crate) remote: Option<&'a RemoteInfo>,
    pub(crate) interval: Duration,
    pub(crate) headers: bool,
}

/// Outcome returned when the borderless inline dynamic status TUI exits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DynamicExitAction {
    /// Exit monitoring while keeping Velocity running in the background.
    Exit,
    /// Transition directly into interactive `attach` for the active Velocity run.
    Attach(ShimRef),
}

/// Highlighted `Root:` cluster topology tree rendered inside the bordered `attach` status panel.
pub(crate) struct FramedClusterTree {
    /// Pinned `Root:` header line (highlighted when monitoring `Root`; includes Root's compact
    /// status badge when monitoring a child server).
    pub(crate) root_header: Line<'static>,
    /// Cluster topology lines beneath `Root:` (active child row styled with `Primary` + `selection()`).
    pub(crate) rows: Vec<Line<'static>>,
    /// Zero-based index into `rows` for the currently monitored child, or `None` when monitoring `Root`.
    pub(crate) active_row: Option<usize>,
}

/// Structured bordered status panel content built for `attach` Inline TUI.
pub(crate) struct FramedStatusPanel {
    pub(crate) title: Line<'static>,
    pub(crate) detail_lines: Vec<Line<'static>>,
    pub(crate) tree: Option<FramedClusterTree>,
}

/// Builds semantic TUI lines for any [`StatusQueryOutput`] (Server, Node, or Cluster),
/// shared by `@status` cards in `attach`.
pub(crate) fn status_card_lines(
    status_output: &StatusQueryOutput,
    remote: Option<&RemoteInfo>,
) -> Vec<Line<'static>> {
    match status_output {
        StatusQueryOutput::Single(single) => match single.domain() {
            kacco::workspace::HostDomain::Server => {
                to_tui_lines(crate::display::server::status::styled_lines(single, remote))
            }
            kacco::workspace::HostDomain::Node => to_tui_lines(status::styled_lines(single, remote)),
        },
        StatusQueryOutput::Cluster(cluster) => {
            let mut lines = to_tui_lines(status::styled_lines(&cluster.root, remote));
            lines.push(Line::default());
            lines.push(Line::from(Span::styled("Root:", tui_style(Role::Important))));
            lines.extend(to_tui_lines(graph::styled_tree_lines(&cluster.graph)));
            lines
        }
    }
}

/// Formats any [`StatusQueryOutput`] into its canonical Raw TSV text (without trailing newline).
pub(crate) fn status_raw_text(status_output: &StatusQueryOutput) -> io::Result<String> {
    let mut bytes = Vec::new();
    match status_output {
        StatusQueryOutput::Single(single) => match single.domain() {
            kacco::workspace::HostDomain::Server => {
                crate::display::server::status::write_raw(&mut bytes, single, false)?;
            }
            kacco::workspace::HostDomain::Node => {
                status::write_raw(&mut bytes, single, false)?;
            }
        },
        StatusQueryOutput::Cluster(cluster) => {
            graph::write_raw(&mut bytes, cluster, false)?;
        }
    }
    let text = String::from_utf8(bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(text.trim_end_matches(['\r', '\n']).to_owned())
}

/// Builds structured `(title, detail_lines, optional Root: tree)` for the bordered dynamic status
/// panel embedded in Node `attach` TUI (positioned between logs and the command input box).
pub(crate) fn framed_panel_content(
    status_output: &StatusQueryOutput,
    _focused_status: Option<&FullStatusOutput>,
    _active_route: Option<&[String]>,
    remote: Option<&RemoteInfo>,
    updated_at: &str,
) -> FramedStatusPanel {
    let root = root_status(status_output);
    let mut root_lines = to_tui_lines(status::styled_lines(root, remote));
    let mut title = if root_lines.is_empty() {
        Line::from(Span::styled("Velocity", tui_style(Role::Important)))
    } else {
        root_lines.remove(0)
    };
    title.spans.push(Span::styled(
        format!(" · {updated_at}"),
        tui_style(Role::Muted),
    ));

    let tree = match status_output {
        StatusQueryOutput::Cluster(cluster) => Some(FramedClusterTree {
            root_header: Line::from(Span::styled("Root:", tui_style(Role::Important))),
            rows: to_tui_lines(graph::styled_tree_lines(&cluster.graph)),
            active_row: None,
        }),
        StatusQueryOutput::Single(_) => None,
    };
    FramedStatusPanel {
        title,
        detail_lines: root_lines,
        tree,
    }
}

/// Runs the auto-sized, borderless inline Ratatui monitor (`Viewport::Inline`), capped at half
/// screen and never entering the alternate screen.
pub(crate) async fn run_inline_tui<F, Fut>(
    initial: StatusQueryOutput,
    ctx: &DynamicStatusContext<'_>,
    mut fetch: F,
) -> Result<DynamicExitAction>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<StatusQueryOutput>>,
{
    let mut view = DynamicViewState {
        status: initial,
        updated_at: current_clock(),
        last_error: None,
        notice: None,
        scroll: 0,
    };

    let (cols, rows) = terminal_size();
    let initial_height = desired_inline_height(&view, ctx, cols, rows);
    let mut screen = InlineScreen::new(Size::new(cols, rows), initial_height)?;
    // Declared AFTER `screen` so Rust drops the reader guard (stopping and joining the blocking
    // crossterm stdin thread) BEFORE `InlineScreen::drop` restores the terminal, even on `?`.
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let _reader = InputReaderGuard::spawn(event_tx);
    let mut interrupt = std::pin::pin!(tokio::signal::ctrl_c());

    screen.draw_view(&mut view, ctx)?;

    let mut next_refresh = tokio::time::Instant::now() + ctx.interval;
    let outcome = 'monitor: loop {
        let timer = tokio::time::sleep_until(next_refresh);
        tokio::pin!(timer);

        let trigger_refresh = tokio::select! {
            biased;
            _ = &mut interrupt => break 'monitor DynamicExitAction::Exit,
            maybe_event = event_rx.recv() => {
                let Some(event) = maybe_event else {
                    break 'monitor DynamicExitAction::Exit;
                };
                match handle_terminal_event(event, &mut view, &mut screen) {
                    LoopCommand::Continue => false,
                    LoopCommand::Redraw => {
                        screen.draw_view(&mut view, ctx)?;
                        false
                    }
                    LoopCommand::RefreshNow => true,
                    LoopCommand::Exit(action) => break 'monitor action,
                }
            }
            _ = &mut timer => true,
        };

        if !trigger_refresh {
            continue;
        }

        let query = fetch();
        tokio::pin!(query);
        let result = loop {
            tokio::select! {
                biased;
                _ = &mut interrupt => break 'monitor DynamicExitAction::Exit,
                maybe_event = event_rx.recv() => {
                    let Some(event) = maybe_event else {
                        break 'monitor DynamicExitAction::Exit;
                    };
                    match handle_terminal_event(event, &mut view, &mut screen) {
                        LoopCommand::Continue | LoopCommand::RefreshNow => {}
                        LoopCommand::Redraw => {
                            screen.draw_view(&mut view, ctx)?;
                        }
                        LoopCommand::Exit(action) => break 'monitor action,
                    }
                }
                fetched = &mut query => break fetched,
            }
        };

        view.notice = None;
        match result {
            Ok(updated) => {
                view.status = updated;
                view.updated_at = current_clock();
                view.last_error = None;
            }
            Err(error) => {
                view.last_error = Some(format!("{error:#}"));
            }
        }
        screen.draw_view(&mut view, ctx)?;
        next_refresh = tokio::time::Instant::now() + ctx.interval;
    };

    Ok(outcome)
}

/// Runs dynamic Velocity status in Console mode (`--no-ui` or non-interactive stdin on TTY),
/// printing timestamped snapshots at fixed-delay `ctx.interval` until `Ctrl+C`.
pub(crate) async fn run_console<F, Fut>(
    initial: StatusQueryOutput,
    ctx: &DynamicStatusContext<'_>,
    mut fetch: F,
) -> Result<()>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<StatusQueryOutput>>,
{
    let style = OutputStyle::new();
    let interval_label = format_interval(ctx.interval);
    let mut frame_index = 0usize;
    let mut interrupt = std::pin::pin!(tokio::signal::ctrl_c());

    if write_console_snapshot(&initial, ctx.remote, &interval_label, frame_index, &style)? {
        return Ok(());
    }
    frame_index += 1;

    loop {
        let sleep = tokio::time::sleep(ctx.interval);
        tokio::pin!(sleep);
        tokio::select! {
            biased;
            _ = &mut interrupt => return Ok(()),
            _ = &mut sleep => {}
        }

        let query = fetch();
        tokio::pin!(query);
        let fetched = tokio::select! {
            biased;
            _ = &mut interrupt => return Ok(()),
            result = &mut query => result,
        };
        match fetched {
            Ok(updated) => {
                if write_console_snapshot(
                    &updated,
                    ctx.remote,
                    &interval_label,
                    frame_index,
                    &style,
                )? {
                    return Ok(());
                }
                frame_index += 1;
            }
            Err(error) => {
                let err_style = OutputStyle::stderr();
                let _ = writeln!(
                    io::stderr(),
                    "{} {}",
                    err_style.warning("status refresh warning:"),
                    err_style.normal(text(&format!("{error:#}")))
                );
            }
        }
    }
}

/// Runs dynamic Velocity status in Raw TSV mode (`--raw` or non-TTY stdout), emitting frames
/// separated by a single blank line (with `-H` header emitted on frame 0 only).
pub(crate) async fn run_raw<F, Fut>(
    initial: StatusQueryOutput,
    ctx: &DynamicStatusContext<'_>,
    mut fetch: F,
) -> Result<()>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<StatusQueryOutput>>,
{
    let mut frame_index = 0usize;
    let mut interrupt = std::pin::pin!(tokio::signal::ctrl_c());

    if write_raw_frame(&initial, ctx.headers && frame_index == 0, frame_index > 0)? {
        return Ok(());
    }
    frame_index += 1;

    loop {
        let sleep = tokio::time::sleep(ctx.interval);
        tokio::pin!(sleep);
        tokio::select! {
            biased;
            _ = &mut interrupt => return Ok(()),
            _ = &mut sleep => {}
        }

        let query = fetch();
        tokio::pin!(query);
        let fetched = tokio::select! {
            biased;
            _ = &mut interrupt => return Ok(()),
            result = &mut query => result,
        };
        match fetched {
            Ok(updated) => {
                if write_raw_frame(&updated, false, frame_index > 0)? {
                    return Ok(());
                }
                frame_index += 1;
            }
            Err(error) => {
                let _ = writeln!(io::stderr(), "status refresh warning: {error:#}");
            }
        }
    }
}

// region: InlineScreen

/// Shared buffered writer that flushes stdout only when `InlineScreen` finishes a
/// synchronized update frame, preventing split-flush flicker across resize + draw.
#[derive(Clone)]
struct SyncStdout {
    inner: Arc<Mutex<SyncStdoutState>>,
}

struct SyncStdoutState {
    buffer: Vec<u8>,
    deferred: bool,
}

impl SyncStdout {
    fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(SyncStdoutState {
                buffer: Vec::with_capacity(4096),
                deferred: false,
            })),
        }
    }

    fn set_deferred(&self, deferred: bool) {
        self.inner.lock().unwrap().deferred = deferred;
    }

    fn flush_now(&self) -> io::Result<()> {
        let mut state = self.inner.lock().unwrap();
        if state.buffer.is_empty() {
            return Ok(());
        }
        let mut stdout = io::stdout().lock();
        let result = stdout.write_all(&state.buffer).and_then(|()| stdout.flush());
        state.buffer.clear();
        result
    }
}

impl Write for SyncStdout {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.lock().unwrap().buffer.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut state = self.inner.lock().unwrap();
        if state.deferred || state.buffer.is_empty() {
            return Ok(());
        }
        let mut stdout = io::stdout().lock();
        let result = stdout.write_all(&state.buffer).and_then(|()| stdout.flush());
        state.buffer.clear();
        result
    }
}

/// Crossterm backend wrapper that buffers frames, caches terminal dimensions, and avoids stdin
/// DSR cursor queries once the background keyboard reader thread is active.
struct InlineBackend {
    inner: CrosstermBackend<SyncStdout>,
    cached_size: Size,
    override_cursor: Option<Position>,
}

impl InlineBackend {
    fn new(writer: SyncStdout, size: Size) -> Self {
        Self {
            inner: CrosstermBackend::new(writer),
            cached_size: size,
            override_cursor: None,
        }
    }

    fn with_known_state(writer: SyncStdout, size: Size, cursor: Position) -> Self {
        Self {
            inner: CrosstermBackend::new(writer),
            cached_size: size,
            override_cursor: Some(cursor),
        }
    }
}

impl Backend for InlineBackend {
    type Error = io::Error;

    fn draw<'a, I>(&mut self, content: I) -> io::Result<()>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        self.inner.draw(content)
    }

    fn append_lines(&mut self, n: u16) -> io::Result<()> {
        self.inner.append_lines(n)
    }

    fn hide_cursor(&mut self) -> io::Result<()> {
        self.inner.hide_cursor()
    }

    fn show_cursor(&mut self) -> io::Result<()> {
        self.inner.show_cursor()
    }

    fn get_cursor_position(&mut self) -> io::Result<Position> {
        if let Some(position) = self.override_cursor.take() {
            return Ok(position);
        }
        self.inner.get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> io::Result<()> {
        self.inner.set_cursor_position(position)
    }

    fn clear(&mut self) -> io::Result<()> {
        self.inner.clear()
    }

    fn clear_region(&mut self, clear_type: ClearType) -> io::Result<()> {
        self.inner.clear_region(clear_type)
    }

    fn size(&self) -> io::Result<Size> {
        Ok(self.cached_size)
    }

    fn window_size(&mut self) -> io::Result<WindowSize> {
        self.inner.window_size()
    }

    fn flush(&mut self) -> io::Result<()> {
        Backend::flush(&mut self.inner)
    }

    fn scroll_region_up(&mut self, region: Range<u16>, amount: u16) -> io::Result<()> {
        self.inner.scroll_region_up(region, amount)
    }

    fn scroll_region_down(&mut self, region: Range<u16>, amount: u16) -> io::Result<()> {
        self.inner.scroll_region_down(region, amount)
    }
}

/// Auto-sized inline Ratatui viewport capped at half screen (never enters alternate screen).
struct InlineScreen {
    terminal: Terminal<InlineBackend>,
    frame: SyncStdout,
    raw: bool,
    _console: crate::logging::ConsoleGuard,
}

impl InlineScreen {
    fn new(size: Size, initial_height: u16) -> io::Result<Self> {
        let console = crate::logging::pause_console();
        let frame = SyncStdout::new();
        let mut screen = Self {
            terminal: Terminal::with_options(
                InlineBackend::new(frame.clone(), size),
                TerminalOptions {
                    viewport: Viewport::Inline(initial_height),
                },
            )?,
            frame,
            raw: false,
            _console: console,
        };
        crossterm::terminal::enable_raw_mode()?;
        screen.raw = true;
        let _ = screen.terminal.hide_cursor();
        let _ = screen.frame.flush_now();
        Ok(screen)
    }

    fn draw_view(
        &mut self,
        view: &mut DynamicViewState,
        ctx: &DynamicStatusContext<'_>,
    ) -> io::Result<()> {
        let (cols, rows) = terminal_size();
        let target_size = Size::new(cols, rows);
        let target_height = desired_inline_height(view, ctx, cols, rows);

        self.frame.set_deferred(true);
        let _ = queue!(self.frame, BeginSynchronizedUpdate);
        let resize_result = self.sync_viewport(target_size, target_height);
        let draw_result = match resize_result {
            Ok(()) => self
                .terminal
                .draw(|frame| render_inline_frame(frame, view, ctx))
                .map(|_| ()),
            Err(error) => Err(error),
        };
        let _ = queue!(self.frame, EndSynchronizedUpdate);
        self.frame.set_deferred(false);
        let flush_result = self.frame.flush_now();
        draw_result.and(flush_result)
    }

    fn sync_viewport(&mut self, target_size: Size, target_height: u16) -> io::Result<()> {
        let current_area = self.terminal.get_frame().area();
        let current_size = self.terminal.size()?;
        if target_height == current_area.height && target_size == current_size {
            return Ok(());
        }

        let rows = target_size.height.max(1);
        let old_y = current_area.y.min(rows.saturating_sub(1));
        let backend = self.terminal.backend_mut();
        backend.set_cursor_position((0, old_y))?;
        backend.clear_region(ClearType::AfterCursor)?;

        let avail = rows.saturating_sub(old_y);
        let new_top = if target_height <= avail {
            old_y
        } else {
            let scroll_up = target_height.saturating_sub(avail);
            backend.set_cursor_position((0, rows.saturating_sub(1)))?;
            backend.append_lines(scroll_up)?;
            rows.saturating_sub(target_height)
        };
        backend.set_cursor_position((0, new_top))?;

        self.terminal = Terminal::with_options(
            InlineBackend::with_known_state(self.frame.clone(), target_size, Position::new(0, new_top)),
            TerminalOptions {
                viewport: Viewport::Inline(target_height),
            },
        )?;
        let _ = self.terminal.hide_cursor();
        Ok(())
    }

    fn viewport_height(&mut self) -> u16 {
        self.terminal.get_frame().area().height
    }
}

impl Drop for InlineScreen {
    fn drop(&mut self) {
        let area = self.terminal.get_frame().area();
        self.frame.set_deferred(false);
        let backend = self.terminal.backend_mut();
        let _ = backend.set_cursor_position((0, area.y));
        let _ = backend.clear_region(ClearType::AfterCursor);
        let _ = self.terminal.show_cursor();
        let _ = self.frame.flush_now();
        if self.raw {
            let _ = crossterm::terminal::disable_raw_mode();
        }
    }
}

fn terminal_size() -> (u16, u16) {
    let (cols, rows) = crossterm::terminal::size().unwrap_or((80, 24));
    (cols.max(20), rows.max(4))
}

fn half_screen_height(terminal_rows: u16) -> u16 {
    let half = (terminal_rows / 2).max(10);
    half.min(terminal_rows.max(1))
}

fn desired_inline_height(
    view: &DynamicViewState,
    ctx: &DynamicStatusContext<'_>,
    cols: u16,
    rows: u16,
) -> u16 {
    let width = cols.max(1);
    let root_lines = build_borderless_root_lines(view, ctx);
    let root_rows = Paragraph::new(root_lines)
        .wrap(Wrap { trim: false })
        .line_count(width)
        .max(1)
        .min(u16::MAX as usize) as u16;

    let cluster_rows = match &view.status {
        StatusQueryOutput::Cluster(cluster) => {
            // Blank separator line + `Cluster:` header + tree lines.
            let tree_rows = graph::styled_tree_lines(&cluster.graph).len().max(1) as u16;
            tree_rows.saturating_add(2)
        }
        StatusQueryOutput::Single(_) => 0,
    };
    let alert_rows = u16::from(build_alert_line(view).is_some());
    // Blank separator line + muted footer keybinds.
    let footer_rows = 2u16;

    let desired = root_rows
        .saturating_add(cluster_rows)
        .saturating_add(alert_rows)
        .saturating_add(footer_rows);
    let max_height = half_screen_height(rows);
    desired.min(max_height).max(3).min(rows.max(1))
}

// endregion

// region: Input handling

struct DynamicViewState {
    status: StatusQueryOutput,
    updated_at: String,
    last_error: Option<String>,
    notice: Option<String>,
    scroll: u16,
}

enum LoopCommand {
    Continue,
    Redraw,
    RefreshNow,
    Exit(DynamicExitAction),
}

/// RAII guard that always stops and joins the blocking crossterm event reader thread before the
/// terminal is restored or stdin is handed off to interactive `attach`.
struct InputReaderGuard {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl InputReaderGuard {
    fn spawn(sender: mpsc::UnboundedSender<Event>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let handle = std::thread::spawn(move || {
            while !stop_flag.load(Ordering::Acquire) {
                match event::poll(Duration::from_millis(50)) {
                    Ok(true) => match event::read() {
                        Ok(ev) => {
                            if sender.send(ev).is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    },
                    Ok(false) => {}
                    Err(_) => break,
                }
            }
        });
        Self {
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for InputReaderGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn handle_terminal_event(
    ev: Event,
    view: &mut DynamicViewState,
    screen: &mut InlineScreen,
) -> LoopCommand {
    match ev {
        Event::Resize(_, _) => LoopCommand::Redraw,
        Event::Key(KeyEvent {
            code,
            modifiers,
            kind: KeyEventKind::Press | KeyEventKind::Repeat,
            ..
        }) => {
            if modifiers.contains(KeyModifiers::CONTROL)
                && matches!(code, KeyCode::Char('c') | KeyCode::Char('C'))
            {
                return LoopCommand::Exit(DynamicExitAction::Exit);
            }
            match code {
                KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::Esc => {
                    LoopCommand::Exit(DynamicExitAction::Exit)
                }
                KeyCode::Char('r') | KeyCode::Char('R') => LoopCommand::RefreshNow,
                KeyCode::Char('a') | KeyCode::Char('A') => {
                    if let Some(reference) = active_attach_reference(&view.status) {
                        LoopCommand::Exit(DynamicExitAction::Attach(reference))
                    } else {
                        view.notice = Some("No active Velocity run available to attach".to_owned());
                        LoopCommand::Redraw
                    }
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    view.scroll = view.scroll.saturating_add(1);
                    LoopCommand::Redraw
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    view.scroll = view.scroll.saturating_sub(1);
                    LoopCommand::Redraw
                }
                KeyCode::PageDown => {
                    let step = screen.viewport_height().saturating_div(2).max(1);
                    view.scroll = view.scroll.saturating_add(step);
                    LoopCommand::Redraw
                }
                KeyCode::PageUp => {
                    let step = screen.viewport_height().saturating_div(2).max(1);
                    view.scroll = view.scroll.saturating_sub(step);
                    LoopCommand::Redraw
                }
                KeyCode::Home => {
                    view.scroll = 0;
                    LoopCommand::Redraw
                }
                KeyCode::End => {
                    view.scroll = u16::MAX;
                    LoopCommand::Redraw
                }
                _ => LoopCommand::Continue,
            }
        }
        _ => LoopCommand::Continue,
    }
}

/// Returns the active root [`ShimRef`] if Velocity is currently attachable (non-exited).
fn active_attach_reference(status: &StatusQueryOutput) -> Option<ShimRef> {
    let FullStatusOutput::Managed(full) = root_status(status) else {
        return None;
    };
    if matches!(full.snapshot.state, State::Exited { .. }) {
        return None;
    }
    Some(full.snapshot.reference.clone())
}

// endregion

// region: Borderless TUI Rendering

fn build_borderless_root_lines(
    view: &DynamicViewState,
    ctx: &DynamicStatusContext<'_>,
) -> Vec<Line<'static>> {
    let mut lines = to_tui_lines(status::styled_lines(root_status(&view.status), ctx.remote));
    if let Some(first) = lines.first_mut() {
        first.spans.push(Span::styled(
            format!(" · {} (every {})", view.updated_at, format_interval(ctx.interval)),
            tui_style(Role::Muted),
        ));
    }
    lines
}

fn render_inline_frame(
    frame: &mut Frame<'_>,
    view: &mut DynamicViewState,
    ctx: &DynamicStatusContext<'_>,
) {
    let area = frame.area();
    if area.height == 0 || area.width == 0 {
        return;
    }

    let alert_line = build_alert_line(view);
    let has_alert = alert_line.is_some();
    let root_lines = build_borderless_root_lines(view, ctx);
    let root_natural = Paragraph::new(root_lines.clone())
        .wrap(Wrap { trim: false })
        .line_count(area.width)
        .max(1)
        .min(u16::MAX as usize) as u16;

    if let StatusQueryOutput::Cluster(cluster) = &view.status {
        let footer_rows = if area.height >= 4 { 2u16 } else { 1u16 };
        let reserved = footer_rows + u16::from(has_alert) + 3;
        let root_height = root_natural.min(area.height.saturating_sub(reserved).max(1));

        let mut constraints = vec![Constraint::Length(root_height), Constraint::Min(2)];
        if has_alert {
            constraints.push(Constraint::Length(1));
        }
        constraints.push(Constraint::Length(footer_rows));
        let areas = Layout::vertical(constraints).split(area);

        frame.render_widget(
            Paragraph::new(root_lines).wrap(Wrap { trim: false }),
            areas[0],
        );

        let tree_lines = to_tui_lines(graph::styled_tree_lines(&cluster.graph));
        let cluster_area = areas[1];
        let header_rows = if cluster_area.height >= 3 { 2u16 } else { 1u16 };
        let [cluster_header_area, cluster_body_area] = Layout::vertical([
            Constraint::Length(header_rows),
            Constraint::Min(0),
        ])
        .areas(cluster_area);

        let visible_rows = cluster_body_area.height as usize;
        let max_scroll = tree_lines.len().saturating_sub(visible_rows);
        let effective_scroll = (view.scroll as usize).min(max_scroll) as u16;
        view.scroll = effective_scroll;

        let mut header_spans = vec![Span::styled("Cluster:", tui_style(Role::Important))];
        if max_scroll > 0 {
            header_spans.push(Span::styled(
                format!(" ({} routes · scroll {}/{})", cluster.graph.children.len(), effective_scroll, max_scroll),
                tui_style(Role::Muted),
            ));
        }
        let header_lines = if header_rows == 2 {
            vec![Line::default(), Line::from(header_spans)]
        } else {
            vec![Line::from(header_spans)]
        };
        frame.render_widget(Paragraph::new(header_lines), cluster_header_area);
        if cluster_body_area.height > 0 {
            frame.render_widget(
                Paragraph::new(tree_lines).scroll((effective_scroll, 0)),
                cluster_body_area,
            );
        }

        let scrollable = max_scroll > 0;
        let footer_area = if let Some(alert) = alert_line {
            frame.render_widget(Paragraph::new(alert), areas[2]);
            areas[3]
        } else {
            areas[2]
        };
        render_footer(frame, footer_area, view, scrollable);
    } else {
        view.scroll = 0;
        let footer_rows = if area.height >= 3 { 2u16 } else { 1u16 };
        let mut constraints = vec![Constraint::Min(1)];
        if has_alert {
            constraints.push(Constraint::Length(1));
        }
        constraints.push(Constraint::Length(footer_rows));
        let areas = Layout::vertical(constraints).split(area);

        frame.render_widget(
            Paragraph::new(root_lines).wrap(Wrap { trim: false }),
            areas[0],
        );
        let footer_area = if let Some(alert) = alert_line {
            frame.render_widget(Paragraph::new(alert), areas[1]);
            areas[2]
        } else {
            areas[1]
        };
        render_footer(frame, footer_area, view, false);
    }
}

fn build_alert_line(view: &DynamicViewState) -> Option<Line<'static>> {
    if let Some(error) = &view.last_error {
        return Some(Line::from(vec![
            Span::styled("Refresh failed: ", tui_style(Role::Danger)),
            Span::styled(text(error), tui_style(Role::Normal)),
        ]));
    }
    if let Some(notice) = &view.notice {
        return Some(Line::from(vec![
            Span::styled("Notice: ", tui_style(Role::Warning)),
            Span::styled(text(notice), tui_style(Role::Normal)),
        ]));
    }
    None
}

fn render_footer(
    frame: &mut Frame<'_>,
    area: ratatui::layout::Rect,
    view: &DynamicViewState,
    scrollable: bool,
) {
    let muted = tui_style(Role::Muted);
    let key = tui_style(Role::Important);
    let mut spans = vec![
        Span::styled("q", key),
        Span::styled("/", muted),
        Span::styled("Esc", key),
        Span::styled("/", muted),
        Span::styled("Ctrl+C", key),
        Span::styled(" exit (keep running)", muted),
    ];
    if active_attach_reference(&view.status).is_some() {
        spans.push(Span::styled(" · ", muted));
        spans.push(Span::styled("a", key));
        spans.push(Span::styled(" attach", muted));
    }
    spans.push(Span::styled(" · ", muted));
    spans.push(Span::styled("r", key));
    spans.push(Span::styled(" refresh", muted));
    if scrollable {
        spans.push(Span::styled(" · ", muted));
        spans.push(Span::styled("↑/↓", key));
        spans.push(Span::styled(" scroll", muted));
    }

    let lines = if area.height >= 2 {
        vec![Line::default(), Line::from(spans)]
    } else {
        vec![Line::from(spans)]
    };
    frame.render_widget(Paragraph::new(lines), area);
}

// endregion

// region: Console & Raw snapshot writers

/// Returns `Ok(true)` when stdout closed (`BrokenPipe`) so the caller can exit cleanly.
fn write_console_snapshot(
    output_status: &StatusQueryOutput,
    remote: Option<&RemoteInfo>,
    interval_label: &str,
    frame_index: usize,
    style: &OutputStyle,
) -> io::Result<bool> {
    let mut stdout = io::stdout().lock();
    let result = (|| -> io::Result<()> {
        if frame_index > 0 {
            writeln!(stdout)?;
        }
        writeln!(
            stdout,
            "{}",
            style.muted(format_args!(
                "─── {} (every {interval_label}) ───",
                current_clock()
            ))
        )?;
        match output_status {
            StatusQueryOutput::Single(single) => status::write_console(&mut stdout, single, remote)?,
            StatusQueryOutput::Cluster(cluster) => {
                graph::write_console(&mut stdout, cluster, remote)?;
            }
        }
        stdout.flush()
    })();
    match result {
        Ok(()) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(true),
        Err(error) => Err(error),
    }
}

/// Returns `Ok(true)` when stdout closed (`BrokenPipe`) so the caller can exit cleanly.
fn write_raw_frame(
    output_status: &StatusQueryOutput,
    headers: bool,
    preceded: bool,
) -> io::Result<bool> {
    let mut stdout = io::stdout().lock();
    let result = (|| -> io::Result<()> {
        if preceded {
            writeln!(stdout)?;
        }
        match output_status {
            StatusQueryOutput::Single(single) => status::write_raw(&mut stdout, single, headers)?,
            StatusQueryOutput::Cluster(cluster) => graph::write_raw(&mut stdout, cluster, headers)?,
        }
        stdout.flush()
    })();
    match result {
        Ok(()) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(true),
        Err(error) => Err(error),
    }
}

fn root_status(status: &StatusQueryOutput) -> &FullStatusOutput {
    match status {
        StatusQueryOutput::Single(single) => single,
        StatusQueryOutput::Cluster(cluster) => &cluster.root,
    }
}

fn current_clock() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

fn format_interval(duration: Duration) -> String {
    let ms = duration.as_millis();
    if ms.is_multiple_of(60_000) {
        format!("{}m", ms / 60_000)
    } else if ms.is_multiple_of(1_000) {
        format!("{}s", ms / 1_000)
    } else {
        format!("{ms}ms")
    }
}

// endregion
