//! Unified framed cards and section dividers rendered identically in inline TUI and Console mode.

use std::io::{self, Write};

use kacco::{
    operations::{shim::FullStatusOutput, status::StatusQueryOutput},
    workspace::HostDomain,
};
use kacco_rich::Role;
use owo_colors::{DynColors, Effect, Style as OwoStyle, XtermColors};
use ratatui::{
    buffer::{Buffer, Cell},
    layout::Rect,
    style::{Color as RatatuiColor, Modifier},
    text::{Line, Span},
    widgets::{Block, Borders, Padding, Paragraph, Widget, Wrap},
};
use unicode_width::UnicodeWidthStr;

use crate::{
    display::{
        node,
        server::{status as server_status, text::sanitize_field},
        styled::{StyledLine, to_tui_lines},
    },
    server::RemoteInfo,
    theme::widgets::style,
};

const ALL_ROLES: [Role; 9] = [
    Role::Primary,
    Role::Secondary,
    Role::Important,
    Role::Normal,
    Role::Muted,
    Role::Success,
    Role::Warning,
    Role::Danger,
    Role::Code,
];

/// Builds semantic styled lines for a single Server or Node [`FullStatusOutput`].
pub(super) fn full_status_styled_lines(
    status: &FullStatusOutput,
    remote: Option<&RemoteInfo>,
) -> Vec<StyledLine> {
    match status.domain() {
        HostDomain::Server => server_status::styled_lines(status, remote),
        HostDomain::Node => node::status::styled_lines(status, remote),
    }
}

/// Builds semantic TUI lines for any [`StatusQueryOutput`] (Server, Node, or Cluster),
/// shared by `@status` cards in `attach`.
pub(super) fn status_card_lines(
    status_output: &StatusQueryOutput,
    remote: Option<&RemoteInfo>,
) -> Vec<Line<'static>> {
    match status_output {
        StatusQueryOutput::Single(single) => {
            to_tui_lines(full_status_styled_lines(single, remote))
        }
        StatusQueryOutput::Cluster(cluster) => {
            let mut lines = to_tui_lines(node::status::styled_lines(&cluster.root, remote));
            lines.push(Line::default());
            lines.push(Line::from(Span::styled("Root:", style(Role::Important))));
            lines.extend(to_tui_lines(node::graph::styled_tree_lines(&cluster.graph)));
            lines
        }
    }
}

/// Formats any [`StatusQueryOutput`] into its canonical Raw TSV text (without trailing newline).
pub(super) fn status_raw_text(status_output: &StatusQueryOutput) -> io::Result<String> {
    let mut bytes = Vec::new();
    match status_output {
        StatusQueryOutput::Single(single) => match single.domain() {
            HostDomain::Server => server_status::write_raw(&mut bytes, single, false)?,
            HostDomain::Node => node::status::write_raw(&mut bytes, single, false)?,
        },
        StatusQueryOutput::Cluster(cluster) => {
            node::graph::write_raw(&mut bytes, cluster, false)?;
        }
    }
    let text = String::from_utf8(bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(text.trim_end_matches(['\r', '\n']).to_owned())
}

/// Builds a framed RCON / stdin / Control response page widget and its required height.
pub(super) fn response<'a>(
    label: &str,
    name: &str,
    origin: &str,
    text: &'a str,
    width: u16,
    first: bool,
    last: bool,
) -> (Paragraph<'a>, u16) {
    let mut borders = Borders::LEFT | Borders::RIGHT;
    if first {
        borders |= Borders::TOP;
    }
    if last {
        borders |= Borders::BOTTOM;
    }
    let role = if origin.is_empty() {
        Role::Primary
    } else {
        Role::Success
    };
    let mut block = Block::new()
        .borders(borders)
        .border_style(style(role))
        .title_style(style(role));
    if first {
        block = block.title(Line::from(vec![
            Span::styled(
                format!(" {label}: "),
                style(role).remove_modifier(Modifier::BOLD),
            ),
            Span::styled(name.to_owned(), style(role).add_modifier(Modifier::BOLD)),
            Span::styled(
                if origin.is_empty() {
                    " ".to_owned()
                } else {
                    format!(" · {origin} ")
                },
                style(role).remove_modifier(Modifier::BOLD),
            ),
        ]));
    }
    let paragraph = Paragraph::new(text).block(block).wrap(Wrap { trim: false });
    let height = paragraph
        .line_count(width)
        .max(usize::from(first) + usize::from(last) + 1)
        .min(u16::MAX as usize) as u16;
    (paragraph, height)
}

/// Builds a framed `Status` card widget (`Status` or `Status: <label>`) with `Role::Primary` borders.
pub(super) fn status_card_widget<'a>(
    label: Option<&str>,
    lines: Vec<Line<'a>>,
    width: u16,
) -> (Paragraph<'a>, u16) {
    let primary = style(Role::Primary);
    let clean_label = label
        .map(sanitize_field)
        .filter(|value| !value.is_empty());
    let title = match clean_label {
        Some(value) => Line::from(vec![
            Span::styled(" Status: ", primary.remove_modifier(Modifier::BOLD)),
            Span::styled(value, primary.add_modifier(Modifier::BOLD)),
            Span::styled(" ", primary.remove_modifier(Modifier::BOLD)),
        ]),
        None => Line::from(Span::styled(" Status ", primary.add_modifier(Modifier::BOLD))),
    };
    let block = Block::new()
        .borders(Borders::ALL)
        .border_style(primary)
        .title_style(primary)
        .padding(Padding::horizontal(1))
        .title(title);
    let paragraph = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false });
    let height = paragraph.line_count(width).max(3).min(u16::MAX as usize) as u16;
    (paragraph, height)
}

/// Builds a framed exit report card widget and its required height.
pub(super) fn exit_report_widget<'a>(
    title: &str,
    role: Role,
    lines: Vec<Line<'a>>,
    width: u16,
) -> (Paragraph<'a>, u16) {
    let block = Block::new()
        .borders(Borders::ALL)
        .border_style(style(role))
        .title_style(style(role))
        .padding(Padding::horizontal(1))
        .title(Line::from(vec![
            Span::styled(" Exit: ", style(role).remove_modifier(Modifier::BOLD)),
            Span::styled(title.to_owned(), style(role).add_modifier(Modifier::BOLD)),
            Span::styled(" ", style(role).remove_modifier(Modifier::BOLD)),
        ]));
    let paragraph = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false });
    let height = paragraph.line_count(width).max(3).min(u16::MAX as usize) as u16;
    (paragraph, height)
}

/// Builds the bordered `Restart: attempt #<n>` block shared by live countdown and final report cards.
pub(super) fn restart_block(attempt: u32) -> Block<'static> {
    Block::new()
        .borders(Borders::ALL)
        .border_style(style(Role::Primary))
        .title_style(style(Role::Primary))
        .padding(Padding::horizontal(1))
        .title(Line::from(vec![
            Span::styled(
                " Restart: ",
                style(Role::Primary).remove_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("attempt #{attempt}"),
                style(Role::Primary).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ", style(Role::Primary).remove_modifier(Modifier::BOLD)),
        ]))
}

/// Builds a framed restart report card widget and its required height.
pub(super) fn restart_report_widget<'a>(
    attempt: u32,
    lines: Vec<Line<'a>>,
    width: u16,
) -> (Paragraph<'a>, u16) {
    let paragraph = Paragraph::new(lines)
        .block(restart_block(attempt))
        .wrap(Wrap { trim: false });
    let height = paragraph.line_count(width).max(3).min(u16::MAX as usize) as u16;
    (paragraph, height)
}

/// Builds the single-row `History` top-border divider.
pub(super) fn history_divider() -> Block<'static> {
    Block::new()
        .borders(Borders::TOP)
        .border_style(style(Role::Muted))
        .title_style(style(Role::Muted))
        .title(" History ")
}

/// Builds a single-row top-border focus-switch divider with a `Role::Secondary` label.
pub(super) fn switch_divider(label: &str) -> Block<'static> {
    let clean = sanitize_field(label);
    Block::new()
        .borders(Borders::TOP)
        .border_style(style(Role::Muted))
        .title(Line::from(Span::styled(
            format!(" {clean} "),
            style(Role::Secondary),
        )))
}

/// Renders a command response card in Console mode using the same Block/Paragraph widgets as TUI.
#[allow(clippy::too_many_arguments)]
pub(super) fn console_response(
    output: &mut impl Write,
    label: &str,
    name: &str,
    origin: &str,
    text: &str,
    width: u16,
    color: bool,
    first: bool,
    last: bool,
) -> io::Result<()> {
    let (widget, height) = response(label, name, origin, text, width.max(3), first, last);
    let mut buffer = Buffer::empty(Rect::new(0, 0, width.max(3), height));
    widget.render(buffer.area, &mut buffer);
    write_buffer(output, &buffer, color)
}

/// Renders a framed `Status` card in Console mode using the same Block/Paragraph widgets as TUI.
pub(super) fn console_status_card(
    output: &mut impl Write,
    label: Option<&str>,
    lines: Vec<Line<'_>>,
    width: u16,
    color: bool,
) -> io::Result<()> {
    let (widget, height) = status_card_widget(label, lines, width.max(5));
    let mut buffer = Buffer::empty(Rect::new(0, 0, width.max(5), height));
    widget.render(buffer.area, &mut buffer);
    write_buffer(output, &buffer, color)
}

/// Renders the restart card in Console mode using the same Primary Block/Paragraph widgets as TUI.
pub(super) fn console_restart_report(
    output: &mut impl Write,
    attempt: u32,
    lines: Vec<Line<'_>>,
    width: u16,
    color: bool,
) -> io::Result<()> {
    let (widget, height) = restart_report_widget(attempt, lines, width.max(5));
    let mut buffer = Buffer::empty(Rect::new(0, 0, width.max(5), height));
    widget.render(buffer.area, &mut buffer);
    write_buffer(output, &buffer, color)
}

/// Renders the exit report card in Console mode using the same Block/Paragraph widgets as TUI.
pub(super) fn console_exit_report(
    output: &mut impl Write,
    title: &str,
    role: Role,
    lines: Vec<Line<'_>>,
    width: u16,
    color: bool,
) -> io::Result<()> {
    let (widget, height) = exit_report_widget(title, role, lines, width.max(5));
    let mut buffer = Buffer::empty(Rect::new(0, 0, width.max(5), height));
    widget.render(buffer.area, &mut buffer);
    write_buffer(output, &buffer, color)
}

/// Renders the `History` divider in Console mode.
pub(super) fn console_divider(output: &mut impl Write, width: u16) -> io::Result<()> {
    let mut buffer = Buffer::empty(Rect::new(0, 0, width.max(1), 1));
    history_divider().render(buffer.area, &mut buffer);
    write_buffer(output, &buffer, crate::terminal::stdout_color_enabled())
}

/// Renders a focus-switch divider in Console mode.
pub(super) fn console_switch_divider(
    output: &mut impl Write,
    label: &str,
    width: u16,
    color: bool,
) -> io::Result<()> {
    let mut buffer = Buffer::empty(Rect::new(0, 0, width.max(1), 1));
    switch_divider(label).render(buffer.area, &mut buffer);
    write_buffer(output, &buffer, color)
}

/// Serializes a rendered Ratatui [`Buffer`] to Console output using `owo_colors` / `crate::theme`,
/// preserving all semantic [`Role`] styles as well as custom loader foreground colors.
fn write_buffer(output: &mut impl Write, buffer: &Buffer, color: bool) -> io::Result<()> {
    let palette = color.then(build_role_palette);
    for row in buffer.content.chunks(buffer.area.width.max(1) as usize) {
        let mut skip = 0;
        for cell in row {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            if let Some(palette) = palette.as_ref()
                && let Some(owo) = cell_owo_style(cell, palette)
            {
                write!(output, "{}", owo.style(cell.symbol()))?;
            } else {
                output.write_all(cell.symbol().as_bytes())?;
            }
            skip = UnicodeWidthStr::width(cell.symbol()).saturating_sub(1);
        }
        writeln!(output)?;
    }
    Ok(())
}

type RolePalette = [(Role, Option<RatatuiColor>, bool); ALL_ROLES.len()];

fn build_role_palette() -> RolePalette {
    ALL_ROLES.map(|role| {
        let role_style = style(role);
        (
            role,
            role_style.fg,
            role_style.add_modifier.contains(Modifier::DIM),
        )
    })
}

fn cell_owo_style(cell: &Cell, palette: &RolePalette) -> Option<OwoStyle> {
    let bold = cell.modifier.contains(Modifier::BOLD);
    let dim = cell.modifier.contains(Modifier::DIM);
    let underlined = cell.modifier.contains(Modifier::UNDERLINED);
    let reversed = cell.modifier.contains(Modifier::REVERSED);

    let mut result = if cell.fg == RatatuiColor::Reset {
        if !(bold || dim || underlined || reversed) {
            return None;
        }
        OwoStyle::new()
    } else if let Some(role) = match_semantic_role(palette, cell.fg, dim) {
        crate::theme::console(role)
            .remove_effect(Effect::Bold)
            .remove_effect(Effect::Dimmed)
    } else {
        ratatui_fg_to_owo(cell.fg)
    };

    if bold {
        result = result.bold();
    }
    if dim {
        result = result.dimmed();
    }
    if underlined {
        result = result.underline();
    }
    if reversed {
        result = result.reversed();
    }
    Some(result)
}

fn match_semantic_role(palette: &RolePalette, fg: RatatuiColor, dim: bool) -> Option<Role> {
    palette
        .iter()
        .find_map(|&(role, role_fg, role_dim)| (role_fg == Some(fg) && role_dim == dim).then_some(role))
        .or_else(|| {
            palette
                .iter()
                .find_map(|&(role, role_fg, _)| (role_fg == Some(fg)).then_some(role))
        })
}

fn ratatui_fg_to_owo(color: RatatuiColor) -> OwoStyle {
    match color {
        RatatuiColor::Reset => OwoStyle::new(),
        RatatuiColor::Black => OwoStyle::new().black(),
        RatatuiColor::Red => OwoStyle::new().red(),
        RatatuiColor::Green => OwoStyle::new().green(),
        RatatuiColor::Yellow => OwoStyle::new().yellow(),
        RatatuiColor::Blue => OwoStyle::new().blue(),
        RatatuiColor::Magenta => OwoStyle::new().magenta(),
        RatatuiColor::Cyan => OwoStyle::new().cyan(),
        RatatuiColor::Gray => OwoStyle::new().white(),
        RatatuiColor::DarkGray => OwoStyle::new().bright_black(),
        RatatuiColor::LightRed => OwoStyle::new().bright_red(),
        RatatuiColor::LightGreen => OwoStyle::new().bright_green(),
        RatatuiColor::LightYellow => OwoStyle::new().bright_yellow(),
        RatatuiColor::LightBlue => OwoStyle::new().bright_blue(),
        RatatuiColor::LightMagenta => OwoStyle::new().bright_magenta(),
        RatatuiColor::LightCyan => OwoStyle::new().bright_cyan(),
        RatatuiColor::White => OwoStyle::new().bright_white(),
        RatatuiColor::Rgb(r, g, b) => OwoStyle::new().truecolor(r, g, b),
        RatatuiColor::Indexed(index) => OwoStyle::new().color(DynColors::Xterm(XtermColors::from(index))),
    }
}
