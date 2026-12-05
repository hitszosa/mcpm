//! Search-specific content rendered with shared browser layout, tables, fields and terminal ownership.

use kacco_rich::Role;
use std::io;

use clap::ValueEnum;
use kacco_lib::source::ProjectInfo;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Modifier,
    text::{Line, Span, Text},
    widgets::{Cell, ListItem, Padding, Paragraph, Row, Wrap},
};
use unicode_width::UnicodeWidthStr;

use super::super::expression::{Expression, ParseError, SyntaxKind, SyntaxSpan};
use super::super::versions;
use super::{Browser, Focus};
use crate::{
    commands::supports::mods::loaders::Loader,
    display::style::text,
    theme::widgets::{self, style},
    widgets::{
        browser::{self, BrowserLayout, Screen, TableColumns, panel, short_line},
        highlighted_line,
    },
};

pub(super) const FIELD_COUNT: usize = 9;
pub(super) const TABLE_HEADER_HEIGHT: u16 = 3;

pub(super) fn field_value(project: &ProjectInfo, field: usize) -> (&'static str, String) {
    match field {
        0 => ("Project Name", project.name.clone()),
        1 => ("slug", project.slug.clone().unwrap_or_else(|| "—".into())),
        2 => ("Source", project.reference.source.0.clone()),
        3 => ("ID", project.reference.id.0.clone()),
        4 => ("Loaders", values(&visible_loaders(&project.loaders))),
        5 => (
            "Minecraft",
            values(&versions::expanded(&project.game_versions)),
        ),
        6 => ("Categories", values(&project.categories)),
        7 => ("Summary", project.summary.clone()),
        _ => (
            "Website",
            project
                .website_url
                .as_ref()
                .map_or_else(|| "—".into(), |url| url.to_string()),
        ),
    }
}

fn values(values: &[String]) -> String {
    if values.is_empty() {
        "—".into()
    } else {
        values.join(", ")
    }
}

fn version_spans(value: &str) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for (index, part) in value.split(',').enumerate() {
        if index > 0 {
            spans.push(Span::styled(",", style(Role::Normal)));
        }
        spans.push(Span::styled(part.to_owned(), style(Role::Muted)));
    }
    spans
}

fn result_versions(
    project: &ProjectInfo,
    catalog: Option<&[String]>,
    width: usize,
) -> Line<'static> {
    let count = versions::expanded(&project.game_versions).len();
    if count == 0 {
        return short_line(version_spans("—"), width);
    }
    let compact = versions::compact(&project.game_versions, catalog);
    let summary = compact.into_iter().take(3).collect::<Vec<_>>().join(", ");
    let total = format!(" (all {count} versions)");
    // Reserve room for the real version count even when a terminal clips the three items.
    let mut line = short_line(
        version_spans(&text(&summary)),
        width.saturating_sub(total.width()),
    );
    line.spans.push(Span::styled(total, style(Role::Muted)));
    short_line(line.spans, width)
}

fn visible_loaders(loaders: &[String]) -> Vec<String> {
    Loader::value_variants()
        .iter()
        .map(|loader| loader.id())
        .filter(|id| loaders.iter().any(|loader| loader.eq_ignore_ascii_case(id)))
        .map(str::to_owned)
        .collect()
}

fn loader_spans(loaders: &[String]) -> Vec<Span<'static>> {
    let loaders = visible_loaders(loaders);
    if loaders.is_empty() {
        return vec![Span::styled("—", style(Role::Muted))];
    }
    let mut spans = Vec::new();
    for (index, loader) in loaders.iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled(", ", style(Role::Muted)));
        }
        spans.push(Span::styled(text(loader), widgets::loader(loader)));
    }
    spans
}

pub(super) fn render(screen: &mut Screen, browser: &mut Browser, loading: &str) -> io::Result<()> {
    screen
        .terminal
        .draw(|frame| draw(frame, browser, loading))?;
    Ok(())
}

pub(super) fn draw(frame: &mut Frame, browser: &mut Browser, loading: &str) {
    browser.search_area = Rect::default();
    browser.tab_areas.clear();
    browser.table_area = Rect::default();
    browser.detail_area = Rect::default();
    browser.session_mut().completion.area = Rect::default();
    let area = frame.area();
    if area.width < 28 || area.height < 16 {
        frame.render_widget(
            Paragraph::new("Enlarge terminal · Esc/q quit · Ctrl-C exit").style(style(Role::Muted)),
            area,
        );
        return;
    }
    // Search is command-specific and stays above the shared browser's title and content.
    let extra_status = if loading.is_empty() {
        browser
            .active_status()
            .map_or(0, |status| status.lines().len().saturating_sub(1)) as u16
    } else {
        0
    };
    let tabs_height = u16::from(browser.sessions.len() > 1);
    let [search, tabs, content, footer_extension] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(tabs_height),
        Constraint::Min(0),
        Constraint::Length(extra_status.min(area.height / 2)),
    ])
    .areas(area);
    browser.search_area = search;
    draw_search(frame, search, browser);
    if tabs.height > 0 {
        draw_tabs(frame, tabs, browser);
    }
    let layout = BrowserLayout::new(
        content,
        browser.full_details,
        browser.focus == Focus::Details,
        0,
        0,
        8,
    );
    let session = browser.session();
    let page = &session.page;
    let query = &session.query;
    let range = if page.projects.is_empty() {
        "0".into()
    } else {
        format!(
            "{}–{}",
            page.offset + 1,
            page.offset + page.projects.len() as u64
        )
    };
    let total = page
        .total
        .map_or_else(|| "?".into(), |total| total.to_string());
    let mut title = vec![
        Span::styled(
            format!("Mod Search · {range} / {total} · "),
            style(Role::Primary),
        ),
        Span::styled(text(&session.display_name), widgets::source(&session.id.0)),
    ];
    if !query.game_versions.is_empty() {
        title.push(Span::styled(
            format!(" · Minecraft {}", text(&query.game_versions.join(" | "))),
            style(Role::Muted),
        ));
    }
    for (index, loader) in query.loaders.iter().enumerate() {
        title.push(Span::styled(
            if index == 0 { " · " } else { " | " },
            style(Role::Muted),
        ));
        title.push(Span::styled(text(loader), widgets::loader(loader)));
    }
    frame.render_widget(
        Paragraph::new(short_line(title, layout.title.width as usize)),
        layout.title,
    );
    if !browser.full_details {
        draw_results(frame, layout.table, browser);
    }
    if layout.details.height > 0 {
        draw_details(frame, layout.details, browser);
    }
    let session = browser.session();
    let context = format!(
        "Selected {} / {} · Search: {}",
        session.table.selected().map_or(0, |index| index + 1),
        session.page.projects.len(),
        text(&session.query.query)
    );
    let (status, role) = if !loading.is_empty() {
        (vec![text(loading)], Role::Muted)
    } else {
        browser
            .active_status()
            .map(|status| (status.lines(), status.role()))
            .unwrap_or((vec![context], Role::Muted))
    };
    let footer = layout.footer.union(footer_extension);
    let help = match browser.focus {
        Focus::Search if browser.session().completion.open() => {
            "↑↓ Suggestion · Enter/Tab Insert · Esc Close · Ctrl-R Retry Versions"
        }
        Focus::Search => "Enter Search · Esc Discard · Tab Switch Card",
        Focus::Results => "↑↓ Select / Cross-page · ←→ / n/p Page · Enter Files",
        Focus::Details => "↑↓ Field · c Copy · Enter Full Details · Home/End",
    };
    let navigation = if browser.sessions.len() > 1 {
        "/ Search · [/] Source · Tab Switch Card · q / Esc Quit"
    } else {
        "/ Search · Tab Switch Card · q / Esc Quit"
    };
    let mut lines = status
        .into_iter()
        .map(|line| short_line(vec![Span::styled(line, style(role))], footer.width as usize))
        .collect::<Vec<_>>();
    lines.extend([
        short_line(
            vec![Span::styled(help, style(Role::Normal))],
            footer.width as usize,
        ),
        short_line(
            vec![Span::styled(navigation, style(Role::Muted))],
            footer.width as usize,
        ),
    ]);
    frame.render_widget(Paragraph::new(lines), footer);
    let search_area = browser.search_area;
    browser.session_mut().completion.draw(frame, search_area);
}

fn draw_tabs(frame: &mut Frame, area: Rect, browser: &mut Browser) {
    let mut spans = Vec::new();
    let mut x = area.x;
    for (index, session) in browser.sessions.iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled("  ", style(Role::Muted)));
            x = x.saturating_add(2);
        }
        let failed = session.effective_status().is_some();
        let label = if failed {
            format!(" {}: {} ! ", index + 1, text(&session.display_name))
        } else {
            format!(" {}: {} ", index + 1, text(&session.display_name))
        };
        let width = label.width().min(area.right().saturating_sub(x) as usize) as u16;
        let rect = Rect::new(x, area.y, width, 1);
        browser.tab_areas.push(rect);
        x = x.saturating_add(width);
        let tab_style = if index == browser.active {
            widgets::selection()
                .patch(widgets::source(&session.id.0))
                .add_modifier(Modifier::BOLD)
        } else if failed {
            style(Role::Danger)
        } else {
            style(Role::Muted)
        };
        spans.push(Span::styled(label, tab_style));
    }
    frame.render_widget(Paragraph::new(short_line(spans, area.width as usize)), area);
}

fn draw_search(frame: &mut Frame, area: Rect, browser: &Browser) {
    let focused = browser.focus == Focus::Search;
    let (parsed, syntax) = Expression::inspect(&browser.draft);
    let error = parsed.err();
    let title = if let Some(error) = &error {
        format!(" Search · {} at column {} ", error.message, error.column)
    } else if browser.draft != browser.committed {
        " Search · edited · Enter to search ".into()
    } else {
        " Search · / to edit ".into()
    };
    let block = panel(title, focused)
        .padding(Padding::horizontal(1))
        .border_style(style(if error.is_some() {
            Role::Warning
        } else if focused {
            Role::Primary
        } else {
            Role::Muted
        }));
    let inner = block.inner(area);
    let value = text(&browser.draft);
    let prefix = text(&browser.draft[..browser.cursor]).width();
    // Start on a character boundary so scrolling never cuts a wide glyph in half.
    let mut start = 0;
    let mut skipped = 0;
    if focused {
        for (index, ch) in value.char_indices() {
            if prefix.saturating_sub(skipped) < usize::from(inner.width) {
                break;
            }
            skipped += unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            start = index + ch.len_utf8();
        }
    }
    frame.render_widget(
        Paragraph::new(search_line(&browser.draft, &syntax, error.as_ref(), start))
            .style(style(Role::Normal))
            .block(block),
        area,
    );
    if focused && inner.width > 0 && inner.height > 0 {
        frame.set_cursor_position((inner.x + prefix.saturating_sub(skipped) as u16, inner.y));
    }
}

/// Keep parser ranges in the original draft; escape controls and clip only after styling.
fn search_line(
    source: &str,
    syntax: &[SyntaxSpan],
    error: Option<&ParseError>,
    start: usize,
) -> Line<'static> {
    let spans = syntax.iter().map(|span| {
        let role = match span.kind {
            SyntaxKind::Field | SyntaxKind::Escape => Role::Primary,
            SyntaxKind::Value => Role::Secondary,
            SyntaxKind::Operator => Role::Important,
            SyntaxKind::Delimiter => Role::Muted,
        };
        (span.range.clone(), style(role))
    });
    let danger = style(Role::Danger).add_modifier(Modifier::UNDERLINED);
    let diagnostic = error.map(|error| (error.range.clone(), danger));
    let mut line = highlighted_line(source, spans.chain(diagnostic));
    if error.is_some_and(|error| error.range.is_empty()) {
        line.spans.push(Span::styled(" ", danger));
    }
    let mut remaining = start;
    Line::from(
        line.spans
            .into_iter()
            .filter_map(|span| {
                let value = text(&span.content);
                let skip = remaining.min(value.len());
                remaining -= skip;
                (skip < value.len()).then(|| Span::styled(value[skip..].to_owned(), span.style))
            })
            .collect::<Vec<_>>(),
    )
}

fn draw_results(frame: &mut Frame, area: Rect, browser: &mut Browser) {
    browser.table_area = area;
    let focused = browser.focus == Focus::Results;
    let block = panel(" Results ", focused);
    let inner = block.inner(area);
    let sizing = TableColumns::new(inner.width, &[1], 0);
    let top = TableColumns::new(inner.width, &[3, 2], 0);
    let header = Row::new([Cell::from(Text::from(vec![
        top.line([vec![Span::raw("Project Name")], vec![Span::raw("Loaders")]]),
        Line::from("Minecraft versions"),
    ]))])
    .height(2)
    .bottom_margin(1)
    .style(style(Role::Muted));
    browser.row_height = 2;
    let row_height = browser.row_height;
    let session = browser.session_mut();
    let empty = session.page.projects.is_empty();
    let rows = session.page.projects.iter().map(|project| {
        Row::new([Cell::from(Text::from(vec![
            top.line([
                vec![Span::styled(text(&project.name), style(Role::Primary))],
                loader_spans(&project.loaders),
            ]),
            result_versions(
                project,
                session.completion.version_catalog(),
                inner.width as usize,
            ),
        ]))])
        .height(row_height)
    });
    // The shared Table owns scrolling; the command only provides rows and selection.
    session.table.select(
        (!empty).then_some(
            session
                .table
                .selected()
                .unwrap_or(0)
                .min(session.page.projects.len().saturating_sub(1)),
        ),
    );
    frame.render_stateful_widget(
        sizing.table(rows, header, block, focused),
        area,
        &mut session.table,
    );
    if empty {
        frame.render_widget(
            Paragraph::new("No mods found. Press / to search.")
                .style(style(Role::Muted))
                .wrap(Wrap { trim: false }),
            Rect {
                y: inner.y.saturating_add(TABLE_HEADER_HEIGHT),
                height: inner.height.saturating_sub(TABLE_HEADER_HEIGHT),
                ..inner
            },
        );
    }
}

fn draw_details(frame: &mut Frame, area: Rect, browser: &mut Browser) {
    browser.detail_area = area;
    let focused = browser.focus == Focus::Details;
    let block = panel(" Details ", focused);
    let inner = block.inner(area);
    let session = browser.session_mut();
    let Some(project) = session.project().cloned() else {
        frame.render_widget(
            Paragraph::new("Select a project to view details.")
                .style(style(Role::Muted))
                .block(block),
            area,
        );
        return;
    };
    let width = inner.width.saturating_sub(2).max(1) as usize;
    session.detail_fields.clear();
    let mut items = Vec::new();
    for field in 0..FIELD_COUNT {
        let (label, value) = field_value(&project, field);
        if field == 5 {
            let label = format!("{label}: ");
            let content = format!("{label}{}", text(&value));
            for (index, line) in textwrap::wrap(&content, width).into_iter().enumerate() {
                let spans = if index == 0 {
                    let mut spans = vec![Span::styled(label.clone(), style(Role::Muted))];
                    spans.extend(version_spans(line.strip_prefix(&label).unwrap_or(&line)));
                    spans
                } else {
                    version_spans(&line)
                };
                items.push(ListItem::new(Line::from(spans)));
                session.detail_fields.push(field);
            }
            continue;
        }
        let paint = match field {
            0 => style(Role::Primary),
            1 => style(Role::Secondary),
            2 => widgets::source(&project.reference.source.0),
            6 | 7 => style(Role::Normal),
            _ => style(Role::Muted),
        };
        let mut spans = vec![Span::styled(format!("{label}: "), style(Role::Muted))];
        if field == 4 {
            spans.extend(loader_spans(&project.loaders));
        } else {
            spans.push(Span::styled(text(&value), paint));
        }
        items.push(ListItem::new(short_line(spans, width)));
        session.detail_fields.push(field);
    }
    // A wrapped field occupies several shared List rows; copying still uses its logical field.
    if session.detail_fields.get(session.detail_row) != Some(&session.field) {
        session.detail_row = session
            .detail_fields
            .iter()
            .position(|&field| field == session.field)
            .unwrap_or(0);
    }
    browser::draw_fields(
        frame,
        area,
        block,
        items,
        session.detail_row,
        &mut session.detail_offset,
        focused,
    );
}
