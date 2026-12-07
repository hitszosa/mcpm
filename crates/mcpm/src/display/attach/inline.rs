//! Ratatui inline viewport and standard widgets; never enters the alternate screen.

use crate::{
    display::node::dynamic_status::{FramedClusterTree, FramedStatusPanel},
    theme::widgets::style,
    widgets::browser::panel,
};
use crossterm::{
    queue,
    terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate},
};
use kacco_rich::Role;
use ratatui::{
    Frame, Terminal, TerminalOptions, Viewport,
    backend::{Backend, ClearType, CrosstermBackend, WindowSize},
    buffer::{Buffer, Cell},
    layout::{Constraint, Layout, Position, Rect, Size},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, Padding, Paragraph, Widget, Wrap},
};
use std::{
    collections::VecDeque,
    io::{self, Write},
    ops::Range,
    sync::{Arc, Mutex},
};
use unicode_width::UnicodeWidthStr;

use super::cards;

pub(super) struct RestartView<'a> {
    pub attempt: u32,
    pub lines: Vec<Line<'a>>,
    pub ratio: f64,
    pub countdown_label: String,
}

pub(super) struct DrawFrame<'a> {
    pub draft: &'a str,
    pub cursor: usize,
    pub input_title: Line<'static>,
    pub input_content: Line<'a>,
    pub confirming: bool,
    pub status: Line<'a>,
    pub partial: &'a str,
    pub node_status: Option<FramedStatusPanel>,
    pub restart: Option<RestartView<'a>>,
    pub suggestions: super::suggestions::render::RenderedPanel<'a>,
    pub speed: Vec<Line<'static>>,
}

pub(super) struct Screen {
    terminal: Terminal<AttachBackend>,
    frame: FrameStdout,
    height: u16,
    node_status_rows: u16,
    restart_rows: u16,
    suggestion_rows: u16,
    speed_rows: u16,
    raw: bool,
    output: VecDeque<Vec<Cell>>,
    // Rows before this boundary belong to output printed before this attachment.
    history_end: u16,
}
impl Screen {
    pub fn new(height: u16, speed: Vec<Line<'static>>) -> io::Result<Self> {
        let frame = FrameStdout::new();
        let mut backend = AttachBackend::new(frame.clone())?;
        let size = backend.size()?;
        let position = backend.get_cursor_position()?;
        let height = height.min(size.height).max(1);
        let speed_rows = Paragraph::new(speed)
            .wrap(Wrap { trim: false })
            .line_count(size.width)
            .min(size.height.saturating_sub(height) as usize) as u16;
        let viewport_height = height.saturating_add(speed_rows);
        let top = size.height.saturating_sub(viewport_height);
        if position.y < top {
            backend.append_lines(top - position.y)?;
        }
        let mut screen = Self {
            terminal: Terminal::with_options(
                backend,
                TerminalOptions {
                    viewport: Viewport::Inline(viewport_height),
                },
            )?,
            frame,
            height,
            node_status_rows: 0,
            restart_rows: 0,
            suggestion_rows: 0,
            speed_rows,
            raw: false,
            output: VecDeque::new(),
            history_end: top,
        };
        let area = screen.terminal.get_frame().area();
        screen
            .terminal
            .backend_mut()
            .set_cursor_position((0, area.y))?;
        screen
            .terminal
            .backend_mut()
            .clear_region(ClearType::AfterCursor)?;
        crossterm::terminal::enable_raw_mode()?;
        screen.raw = true;
        Ok(screen)
    }
    pub fn has_terminal_resized(&self) -> bool {
        self.terminal.backend().has_resized()
    }
    /// Caller pauses the keyboard reader while Ratatui queries the cursor position on terminal resize.
    pub fn sync_terminal_size(&mut self) -> io::Result<()> {
        let size = self.terminal.backend_mut().refresh_size()?;
        self.terminal.autoresize()?;
        self.height = self.height.min(size.height.max(1));
        Ok(())
    }
    pub fn resize(&mut self, grow: bool) -> io::Result<()> {
        let size = self.terminal.size()?;
        self.height = if grow {
            self.height.saturating_add(1)
        } else {
            self.height.saturating_sub(1)
        }
        .max(3)
        .min(size.height.max(1));
        Ok(())
    }
    fn with_sync_frame(
        &mut self,
        render: impl FnOnce(&mut Self) -> io::Result<()>,
    ) -> io::Result<()> {
        self.frame.begin_sync()?;
        match render(self) {
            Ok(()) => self.frame.end_sync(),
            Err(error) => {
                self.frame.discard_deferred();
                Err(error)
            }
        }
    }
    fn resize_viewport(&mut self, target: u16) -> io::Result<()> {
        let size = self.terminal.size()?;
        if target == self.terminal.get_frame().area().height {
            return Ok(());
        }
        let previous = self.terminal.get_frame().area();
        let top = size.height.saturating_sub(target);
        let visible = self.output.len().min(top as usize) as u16;
        let start = top - visible;
        self.history_end = self.history_end.min(previous.y);
        self.terminal.backend_mut().hide_cursor()?;
        // The cache owns only our output. Preserve unknown terminal rows by scrolling
        // them upward before a larger viewport or replay would occupy their cells.
        let preserve = self.history_end.saturating_sub(start);
        if preserve > 0 {
            self.terminal
                .backend_mut()
                .set_cursor_position((0, previous.y))?;
            self.terminal
                .backend_mut()
                .clear_region(ClearType::AfterCursor)?;
            self.terminal
                .backend_mut()
                .set_cursor_position((0, size.height.saturating_sub(1)))?;
            self.terminal.backend_mut().append_lines(preserve)?;
            self.history_end -= preserve;
        }
        let mut restored = Buffer::empty(Rect::new(0, start, size.width, visible));
        for (offset, row) in self.output.iter().rev().take(top as usize).enumerate() {
            let y = top as usize - offset - 1;
            for (x, cell) in row.iter().take(size.width as usize).enumerate() {
                restored[(x as u16, y as u16)] = cell.clone();
            }
        }
        paint_history_rows(
            self.terminal.backend_mut(),
            self.history_end,
            top,
            size.width,
            &restored,
        )?;
        self.terminal.backend_mut().set_cursor_position((0, top))?;
        let backend = AttachBackend::with_known_state(self.frame.clone(), size, Position::new(0, top));
        self.terminal = Terminal::with_options(
            backend,
            TerminalOptions {
                viewport: Viewport::Inline(target),
            },
        )?;
        // Growing the viewport claims rows previously occupied by logs. A fresh
        // Terminal assumes blank cells, so explicitly clear the newly owned area.
        self.terminal.backend_mut().set_cursor_position((0, top))?;
        self.terminal
            .backend_mut()
            .clear_region(ClearType::AfterCursor)?;
        Ok(())
    }
    fn insert_before(
        &mut self,
        height: u16,
        render: impl FnOnce(&mut Buffer),
    ) -> io::Result<()> {
        let limit = self.terminal.size()?.height as usize;
        let previous_top = self.terminal.get_frame().area().y;
        self.with_sync_frame(|screen| {
            let output = &mut screen.output;
            screen.terminal.insert_before(height, |buffer| {
                render(buffer);
                remember(output, buffer, limit);
            })
        })?;
        self.scrolled_output(height, previous_top);
        Ok(())
    }
    pub fn line(&mut self, line: Line<'_>) -> io::Result<()> {
        let width = self.terminal.size()?.width.max(1);
        let paragraph = Paragraph::new(line).wrap(Wrap { trim: false });
        let height = paragraph.line_count(width).max(1).min(u16::MAX as usize) as u16;
        self.insert_before(height, |buffer| paragraph.render(buffer.area, buffer))
    }
    pub fn divider(&mut self) -> io::Result<()> {
        let block = cards::history_divider();
        self.insert_before(1, |buffer| block.render(buffer.area, buffer))
    }
    pub fn switch_divider(&mut self, label: &str) -> io::Result<()> {
        let block = cards::switch_divider(label);
        self.insert_before(1, |buffer| block.render(buffer.area, buffer))
    }
    pub fn rcon(
        &mut self,
        label: &str,
        name: &str,
        origin: &str,
        text: &str,
        first: bool,
        last: bool,
    ) -> io::Result<()> {
        let width = self.terminal.size()?.width.max(1);
        let (widget, height) = cards::response(label, name, origin, text, width, first, last);
        self.insert_before(height, |buffer| widget.render(buffer.area, buffer))
    }
    pub fn status_card(&mut self, label: Option<&str>, lines: Vec<Line<'_>>) -> io::Result<()> {
        let width = self.terminal.size()?.width.max(1);
        let (widget, height) = cards::status_card_widget(label, lines, width);
        self.insert_before(height, |buffer| widget.render(buffer.area, buffer))
    }
    pub fn exit_report(
        &mut self,
        title: &str,
        role: Role,
        lines: Vec<Line<'_>>,
    ) -> io::Result<()> {
        let width = self.terminal.size()?.width.max(1);
        let (widget, height) = cards::exit_report_widget(title, role, lines, width);
        self.insert_before(height, |buffer| widget.render(buffer.area, buffer))
    }
    pub fn restart_report(&mut self, attempt: u32, lines: Vec<Line<'_>>) -> io::Result<()> {
        let width = self.terminal.size()?.width.max(1);
        let (widget, height) = cards::restart_report_widget(attempt, lines, width);
        self.insert_before(height, |buffer| widget.render(buffer.area, buffer))
    }

    fn scrolled_output(&mut self, lines: u16, previous_top: u16) {
        let advanced = self
            .terminal
            .get_frame()
            .area()
            .y
            .saturating_sub(previous_top);
        self.history_end = self
            .history_end
            .saturating_sub(lines.saturating_sub(advanced));
    }
    pub fn draw(&mut self, frame_data: DrawFrame<'_>) -> io::Result<()> {
        let DrawFrame {
            draft,
            cursor,
            input_title,
            input_content,
            confirming,
            status,
            partial,
            node_status,
            restart,
            suggestions,
            speed,
        } = frame_data;
        let size = self.terminal.size()?;
        let speed = Paragraph::new(speed)
            .style(style(Role::Muted))
            .wrap(Wrap { trim: false });
        self.speed_rows = speed
            .line_count(size.width)
            .min(size.height.saturating_sub(self.height) as usize) as u16;
        let content_width = size.width.saturating_sub(4).max(1);
        let after_speed = size
            .height
            .saturating_sub(self.height)
            .saturating_sub(self.speed_rows);
        self.restart_rows = match &restart {
            Some(view) if after_speed >= 3 => {
                let info_rows = Paragraph::new(view.lines.clone())
                    .wrap(Wrap { trim: false })
                    .line_count(content_width);
                info_rows
                    .saturating_add(3)
                    .min(after_speed as usize) as u16
            }
            Some(_) if after_speed >= 1 => 1,
            _ => 0,
        };
        let available = after_speed.saturating_sub(self.restart_rows);
        self.suggestion_rows = if suggestions.panel_rows == 0 || available < 2 {
            0
        } else {
            suggestions
                .panel_rows
                .saturating_add(1)
                .min(available as usize) as u16
        };
        let after_hints = available.saturating_sub(self.suggestion_rows);
        let log_reserve = if size.height >= 12 { 4 } else { 0 };
        let status_budget = after_hints.saturating_sub(log_reserve);
        self.node_status_rows = match &node_status {
            Some(view) if status_budget >= 3 => {
                let body_rows = status_panel_natural_rows(view);
                body_rows.saturating_add(2).min(status_budget as usize) as u16
            }
            _ => 0,
        };
        let scroll = if self.suggestion_rows > 1
            && let Some(selected_index) = suggestions.selected
        {
            let mut row_height = 0usize;
            let mut selected_start = 0usize;
            let mut selected_end = 0usize;
            for (index, line) in suggestions.rows.iter().enumerate() {
                let height = Paragraph::new(line.clone())
                    .wrap(Wrap { trim: false })
                    .line_count(content_width);
                if index == selected_index {
                    selected_start = row_height;
                    selected_end = row_height.saturating_add(height);
                    break;
                }
                row_height = row_height.saturating_add(height);
            }
            selected_end
                .saturating_sub(self.suggestion_rows.saturating_sub(1) as usize)
                .min(selected_start)
                .min(u16::MAX as usize) as u16
        } else {
            0
        };
        let target_viewport = self
            .height
            .saturating_add(self.node_status_rows)
            .saturating_add(self.restart_rows)
            .saturating_add(self.suggestion_rows)
            .saturating_add(self.speed_rows)
            .min(size.height.max(1));
        self.with_sync_frame(|screen| {
            screen.resize_viewport(target_viewport)?;
            let node_status_rows = screen.node_status_rows;
            let restart_rows = screen.restart_rows;
            let suggestion_rows = screen.suggestion_rows;
            let speed_rows = screen.speed_rows;
            screen.terminal.draw(|frame| {
                let [
                    restart_area,
                    node_status_area,
                    hints,
                    input,
                    footer,
                    traffic,
                ] = Layout::vertical([
                    Constraint::Length(restart_rows),
                    Constraint::Length(node_status_rows),
                    Constraint::Length(suggestion_rows),
                    Constraint::Min(1),
                    Constraint::Length(1),
                    Constraint::Length(speed_rows),
                ])
                .areas(frame.area());
                if let Some(view) = restart
                    && restart_area.height > 0
                {
                    let gauge = Gauge::default()
                        .use_unicode(true)
                        .gauge_style(style(Role::Primary))
                        .ratio(view.ratio.clamp(0.0, 1.0))
                        .label(view.countdown_label);
                    if restart_area.height >= 3 {
                        let block = cards::restart_block(view.attempt);
                        let inner = block.inner(restart_area);
                        frame.render_widget(block, restart_area);
                        if inner.height >= 2 {
                            let [info_area, gauge_area] = Layout::vertical([
                                Constraint::Min(1),
                                Constraint::Length(1),
                            ])
                            .areas(inner);
                            frame.render_widget(
                                Paragraph::new(view.lines).wrap(Wrap { trim: false }),
                                info_area,
                            );
                            frame.render_widget(gauge, gauge_area);
                        } else if inner.height == 1 {
                            frame.render_widget(gauge, inner);
                        }
                    } else {
                        frame.render_widget(gauge, restart_area);
                    }
                }
                if let Some(view) = node_status
                    && node_status_area.height >= 3
                {
                    let block = panel(view.title, false).padding(Padding::horizontal(1));
                    let inner = block.inner(node_status_area);
                    frame.render_widget(block, node_status_area);
                    render_status_panel_inner(frame, inner, view.detail_lines, view.tree);
                }
                if hints.height > 0 {
                    let hint_frame = Block::new()
                        .borders(Borders::TOP | Borders::LEFT | Borders::RIGHT)
                        .border_style(style(Role::Muted))
                        .title(Line::styled(suggestions.title, style(Role::Muted)))
                        .padding(Padding::horizontal(1));
                    frame.render_widget(
                        Paragraph::new(suggestions.rows)
                            .wrap(Wrap { trim: false })
                            .scroll((scroll, 0))
                            .block(hint_frame),
                        hints,
                    );
                }
                let width = input.width.saturating_sub(4) as usize;
                let cursor_width = UnicodeWidthStr::width(&draft[..cursor]);
                let horizontal = cursor_width.saturating_sub(width.saturating_sub(1));
                let mut input_block = panel(input_title, true).padding(Padding::horizontal(1));
                if confirming {
                    input_block = input_block.border_style(style(Role::Warning));
                }
                frame.render_widget(
                    Paragraph::new(input_content)
                        .block(input_block)
                        .scroll((0, horizontal.min(u16::MAX as usize) as u16)),
                    input,
                );
                let footer_widget = if partial.is_empty() {
                    Paragraph::new(status)
                } else {
                    Paragraph::new(partial).style(style(Role::Muted))
                };
                frame.render_widget(footer_widget, footer);
                frame.render_widget(speed, traffic);
                if input.width > 4 && input.height > 1 {
                    frame.set_cursor_position((
                        input.x
                            + 2
                            + cursor_width
                                .saturating_sub(horizontal)
                                .min(width.saturating_sub(1)) as u16,
                        input.y + 1,
                    ));
                }
            })?;
            Ok(())
        })
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        let area = self.terminal.get_frame().area();
        self.frame.discard_deferred();
        let backend = self.terminal.backend_mut();
        let _ = backend.set_cursor_position((0, area.y));
        let _ = backend.clear_region(ClearType::AfterCursor);
        let _ = self.terminal.show_cursor();
        let _ = self.terminal.backend_mut().flush();
        if self.raw {
            let _ = crossterm::terminal::disable_raw_mode();
        }
    }
}

fn status_panel_natural_rows(panel: &FramedStatusPanel) -> usize {
    let details = panel.detail_lines.len();
    match &panel.tree {
        Some(tree) => {
            let separator = usize::from(details > 0);
            details
                .saturating_add(separator)
                .saturating_add(1)
                .saturating_add(tree.rows.len())
                .max(1)
        }
        None => details.max(1),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StatusPanelLayout {
    details_height: u16,
    separator_height: u16,
    tree_header_height: u16,
    tree_body_height: u16,
    tree_scroll: u16,
}

fn compute_status_panel_layout(
    inner_height: u16,
    detail_count: usize,
    tree_rows: usize,
    active_row: Option<usize>,
) -> StatusPanelLayout {
    if inner_height == 0 {
        return StatusPanelLayout {
            details_height: 0,
            separator_height: 0,
            tree_header_height: 0,
            tree_body_height: 0,
            tree_scroll: 0,
        };
    }

    let separator = usize::from(detail_count > 0);
    let total_natural = detail_count
        .saturating_add(separator)
        .saturating_add(1)
        .saturating_add(tree_rows);

    if total_natural <= inner_height as usize {
        return StatusPanelLayout {
            details_height: detail_count as u16,
            separator_height: separator as u16,
            tree_header_height: 1,
            tree_body_height: tree_rows as u16,
            tree_scroll: 0,
        };
    }

    // Overflow: guarantee priority space for the pinned `Root:` header and visible tree rows
    // so the cluster tree is never clipped off-screen.
    let min_tree_body = tree_rows
        .min(4)
        .min(inner_height.saturating_sub(1) as usize);
    let min_tree_area = 1usize.saturating_add(min_tree_body);
    let remaining_for_details = (inner_height as usize).saturating_sub(min_tree_area);

    let (details_height, separator_height) = if detail_count > 0 && remaining_for_details >= 2 {
        (detail_count.min(remaining_for_details - 1) as u16, 1)
    } else if detail_count > 0 && remaining_for_details == 1 {
        (1, 0)
    } else {
        (0, 0)
    };

    let tree_area = inner_height
        .saturating_sub(details_height)
        .saturating_sub(separator_height);
    let tree_header_height = tree_area.min(1);
    let tree_body_height = tree_area.saturating_sub(tree_header_height);

    let visible = tree_body_height as usize;
    let max_scroll = tree_rows.saturating_sub(visible);
    let tree_scroll = if visible == 0 || max_scroll == 0 {
        0
    } else if let Some(idx) = active_row {
        let clamped = idx.min(tree_rows.saturating_sub(1));
        clamped
            .saturating_sub(visible / 2)
            .min(max_scroll)
            .min(u16::MAX as usize) as u16
    } else {
        0
    };

    StatusPanelLayout {
        details_height,
        separator_height,
        tree_header_height,
        tree_body_height,
        tree_scroll,
    }
}

fn render_status_panel_inner(
    frame: &mut Frame<'_>,
    inner: Rect,
    detail_lines: Vec<Line<'static>>,
    tree: Option<FramedClusterTree>,
) {
    if inner.height == 0 || inner.width == 0 {
        return;
    }
    let Some(mut tree) = tree else {
        frame.render_widget(Paragraph::new(detail_lines), inner);
        return;
    };

    let layout = compute_status_panel_layout(
        inner.height,
        detail_lines.len(),
        tree.rows.len(),
        tree.active_row,
    );
    let [details_area, _separator, tree_header_area, tree_body_area] = Layout::vertical([
        Constraint::Length(layout.details_height),
        Constraint::Length(layout.separator_height),
        Constraint::Length(layout.tree_header_height),
        Constraint::Length(layout.tree_body_height),
    ])
    .areas(inner);

    if layout.details_height > 0 {
        frame.render_widget(Paragraph::new(detail_lines), details_area);
    }
    if layout.tree_header_height > 0 {
        let visible = layout.tree_body_height as usize;
        if visible > 0 && tree.rows.len() > visible {
            let start = layout.tree_scroll as usize + 1;
            let end = (layout.tree_scroll as usize + visible).min(tree.rows.len());
            tree.root_header.spans.push(Span::styled(
                format!("  ({start}–{end}/{})", tree.rows.len()),
                style(Role::Muted),
            ));
        }
        frame.render_widget(Paragraph::new(tree.root_header), tree_header_area);
        if tree.root_active {
            frame
                .buffer_mut()
                .set_style(tree_header_area, crate::theme::widgets::selection());
        }
    }
    if layout.tree_body_height > 0 {
        frame.render_widget(
            Paragraph::new(tree.rows).scroll((layout.tree_scroll, 0)),
            tree_body_area,
        );
        if let Some(active_idx) = tree.active_row {
            let scroll = layout.tree_scroll as usize;
            let visible_end = scroll.saturating_add(layout.tree_body_height as usize);
            if active_idx >= scroll && active_idx < visible_end {
                let row_y = tree_body_area.y + (active_idx - scroll) as u16;
                let row_rect = Rect::new(tree_body_area.x, row_y, tree_body_area.width, 1);
                frame
                    .buffer_mut()
                    .set_style(row_rect, crate::theme::widgets::selection());
            }
        }
    }
}

pub(crate) const fn modifier_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "Option"
    } else {
        "Alt"
    }
}

fn remember(output: &mut VecDeque<Vec<Cell>>, buffer: &Buffer, limit: usize) {
    for row in buffer.content.chunks(buffer.area.width.max(1) as usize) {
        output.push_back(row.to_vec());
        while output.len() > limit {
            output.pop_front();
        }
    }
}

fn paint_history_rows(
    backend: &mut AttachBackend,
    history_end: u16,
    top: u16,
    width: u16,
    restored: &Buffer,
) -> io::Result<()> {
    let default_cell = Cell::default();
    for y in history_end..top {
        if y < restored.area.top() || y >= restored.area.bottom() {
            backend.set_cursor_position((0, y))?;
            backend.clear_region(ClearType::UntilNewLine)?;
            continue;
        }
        let mut row_end = 0u16;
        let mut x = 0u16;
        while x < width {
            let cell = &restored[(x, y)];
            let cell_width = UnicodeWidthStr::width(cell.symbol()).max(1) as u16;
            if x.saturating_add(cell_width) > width {
                break;
            }
            if cell != &default_cell {
                row_end = x.saturating_add(cell_width);
            }
            x = x.saturating_add(cell_width);
        }
        if row_end > 0 {
            let mut cells = Vec::with_capacity(row_end as usize);
            let mut x = 0u16;
            while x < row_end {
                let cell = &restored[(x, y)];
                let cell_width = UnicodeWidthStr::width(cell.symbol()).max(1) as u16;
                if x.saturating_add(cell_width) > width {
                    break;
                }
                cells.push((x, y, cell));
                x = x.saturating_add(cell_width);
            }
            backend.draw(cells.into_iter())?;
        }
        if row_end < width {
            backend.set_cursor_position((row_end, y))?;
            backend.clear_region(ClearType::UntilNewLine)?;
        }
    }
    Ok(())
}

struct FrameBuffer {
    buffer: Vec<u8>,
    deferred: bool,
}

/// Shared stdout buffer so synchronized frames flush in a single write syscall even across
/// inline viewport recreation.
#[derive(Clone)]
struct FrameStdout {
    inner: Arc<Mutex<FrameBuffer>>,
}

impl FrameStdout {
    fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(FrameBuffer {
                buffer: Vec::with_capacity(8192),
                deferred: false,
            })),
        }
    }

    fn begin_sync(&self) -> io::Result<()> {
        let mut state = self.inner.lock().unwrap();
        state.deferred = true;
        queue!(state.buffer, BeginSynchronizedUpdate)
    }

    fn end_sync(&self) -> io::Result<()> {
        let mut state = self.inner.lock().unwrap();
        queue!(state.buffer, EndSynchronizedUpdate)?;
        state.deferred = false;
        flush_buffer(&mut state.buffer)
    }

    fn discard_deferred(&self) {
        let mut state = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.deferred {
            state.buffer.clear();
            state.deferred = false;
        }
    }
}

fn flush_buffer(buffer: &mut Vec<u8>) -> io::Result<()> {
    if buffer.is_empty() {
        return Ok(());
    }
    let stdout = io::stdout();
    let mut lock = stdout.lock();
    let result = lock.write_all(buffer).and_then(|()| lock.flush());
    buffer.clear();
    result
}

impl Write for FrameStdout {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.lock().unwrap().buffer.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut state = self.inner.lock().unwrap();
        if state.deferred {
            Ok(())
        } else {
            flush_buffer(&mut state.buffer)
        }
    }
}

/// Crossterm backend wrapper that buffers frames, caches terminal size until explicitly synced,
/// and avoids redundant DSR cursor queries when the cursor was just positioned by `Screen`.
struct AttachBackend {
    inner: CrosstermBackend<FrameStdout>,
    cached_size: Size,
    override_cursor: Option<Position>,
}

impl AttachBackend {
    fn new(writer: FrameStdout) -> io::Result<Self> {
        let inner = CrosstermBackend::new(writer);
        let cached_size = inner.size()?;
        Ok(Self {
            inner,
            cached_size,
            override_cursor: None,
        })
    }

    fn with_known_state(writer: FrameStdout, size: Size, cursor: Position) -> Self {
        Self {
            inner: CrosstermBackend::new(writer),
            cached_size: size,
            override_cursor: Some(cursor),
        }
    }

    fn has_resized(&self) -> bool {
        self.inner
            .size()
            .is_ok_and(|size| size != self.cached_size)
    }

    fn refresh_size(&mut self) -> io::Result<Size> {
        self.cached_size = self.inner.size()?;
        Ok(self.cached_size)
    }
}

impl Backend for AttachBackend {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_panel_layout_expands_naturally_and_scrolls_active_row_into_view_on_overflow() {
        // Fits naturally with zero scroll.
        let fit = compute_status_panel_layout(14, 5, 6, Some(4));
        assert_eq!(
            fit,
            StatusPanelLayout {
                details_height: 5,
                separator_height: 1,
                tree_header_height: 1,
                tree_body_height: 6,
                tree_scroll: 0,
            }
        );

        // Overflow keeps full details when tree still gets generous rows, and centers active_row.
        let overflow = compute_status_panel_layout(12, 4, 20, Some(15));
        assert_eq!(overflow.details_height, 4);
        assert_eq!(overflow.separator_height, 1);
        assert_eq!(overflow.tree_header_height, 1);
        assert_eq!(overflow.tree_body_height, 6);
        let scroll = overflow.tree_scroll as usize;
        assert!(scroll <= 15 && 15 < scroll + overflow.tree_body_height as usize);

        // Tight inner height prioritizes pinned Root: header + tree rows over overflowing details.
        let tight = compute_status_panel_layout(5, 8, 12, Some(11));
        assert_eq!(tight.tree_header_height, 1);
        assert_eq!(tight.tree_body_height, 4);
        assert_eq!(tight.details_height, 0);
        assert_eq!(tight.tree_scroll, 8);
    }

    #[test]
    fn status_panel_highlights_entire_row_width_for_root_and_active_child() {
        use ratatui::{backend::TestBackend, style::Modifier};

        let sel = crate::theme::widgets::selection();
        let assert_row_selected = |buf: &Buffer, y: u16, expected: bool| {
            for x in 0..buf.area.width {
                let cell = &buf[(x, y)];
                if let Some(bg) = sel.bg {
                    assert_eq!(cell.bg == bg, expected, "cell ({x}, {y}) bg mismatch");
                } else {
                    assert_eq!(
                        cell.modifier.contains(Modifier::REVERSED),
                        expected,
                        "cell ({x}, {y}) reversed mismatch"
                    );
                }
            }
        };

        // Case 1: Root focused -> entire `Root:` row highlighted across all 40 columns.
        let mut root_term = Terminal::new(TestBackend::new(40, 5)).unwrap();
        root_term
            .draw(|frame| {
                let tree = FramedClusterTree {
                    root_header: Line::from("Root:"),
                    root_active: true,
                    rows: vec![Line::from("├─ lobby"), Line::from("└─ survival")],
                    active_row: None,
                };
                render_status_panel_inner(
                    frame,
                    frame.area(),
                    vec![Line::from("Node details")],
                    Some(tree),
                );
            })
            .unwrap();
        let root_buf = root_term.backend().buffer();
        assert_row_selected(root_buf, 0, false); // details
        assert_row_selected(root_buf, 2, true); // full-width Root: header
        assert_row_selected(root_buf, 3, false); // lobby
        assert_row_selected(root_buf, 4, false); // survival

        // Case 2: Child focused -> entire active child row highlighted across all 40 columns.
        let mut child_term = Terminal::new(TestBackend::new(40, 5)).unwrap();
        child_term
            .draw(|frame| {
                let tree = FramedClusterTree {
                    root_header: Line::from("Root:  [Velocity]  Running"),
                    root_active: false,
                    rows: vec![Line::from("├─ lobby"), Line::from("└─ survival")],
                    active_row: Some(1),
                };
                render_status_panel_inner(
                    frame,
                    frame.area(),
                    vec![Line::from("Child details")],
                    Some(tree),
                );
            })
            .unwrap();
        let child_buf = child_term.backend().buffer();
        assert_row_selected(child_buf, 2, false); // Root summary header not highlighted
        assert_row_selected(child_buf, 3, false); // lobby
        assert_row_selected(child_buf, 4, true); // full-width survival row
    }
}
