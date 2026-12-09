//! Sole `ratatui` presentation layer for attach suggestions and input diagnostics.

use super::{
    ArgumentsPanel, CommandsPanel, Diagnostic, DiagnosticKind, Panel, Recommendation,
    SuggestionFrame, head::clamp_cursor, syntax::Emphasis,
};
use crate::theme::widgets::style;
use kacco_rich::Role;
use ratatui::{
    style::Modifier,
    text::{Line, Span},
};

/// Active confirmation prompt metadata rendered in the input title when holding submission.
pub(in super::super) struct ConfirmationInfo<'a> {
    pub reason: &'a str,
    pub remaining_secs: u64,
}

/// Pre-rendered suggestion panel lines and scroll/height metadata for `inline::Screen`.
pub(in super::super) struct RenderedPanel<'a> {
    pub rows: Vec<Line<'a>>,
    pub title: String,
    pub selected: Option<usize>,
    /// Fixed content row budget when open (`0` when panel is hidden).
    pub panel_rows: usize,
}

/// Pre-rendered input box title and multi-range highlighted draft line for `inline::Screen`.
pub(in super::super) struct RenderedInput<'a> {
    pub title: Line<'static>,
    pub content: Line<'a>,
}

/// Renders the suggestion panel from a pure-data [`SuggestionFrame`].
pub(in super::super) fn panel<'a>(frame: &SuggestionFrame<'a>) -> RenderedPanel<'a> {
    match &frame.panel {
        Panel::Hidden => RenderedPanel {
            rows: Vec::new(),
            title: String::new(),
            selected: None,
            panel_rows: 0,
        },
        Panel::Commands(commands) => render_commands(commands),
        Panel::Arguments(arguments) => render_arguments(arguments),
    }
}

/// Renders the input title and multi-diagnostic highlighted input line.
pub(in super::super) fn input<'a>(
    draft: &'a str,
    frame: &SuggestionFrame<'a>,
    confirmation: Option<&ConfirmationInfo<'_>>,
    modifier: &'static str,
) -> RenderedInput<'a> {
    let title = render_input_title(
        frame.input_heading,
        frame.input_context,
        frame.is_builtin,
        &frame.diagnostics,
        confirmation,
        modifier,
    );
    let content = render_input_content(draft, &frame.diagnostics);
    RenderedInput { title, content }
}

fn render_commands<'a>(panel: &CommandsPanel<'a>) -> RenderedPanel<'a> {
    let panel_rows = panel.max_items.saturating_add(panel.notices.len().max(1));
    let title = if let Some(rel) = panel.selected_in_window {
        let abs = panel.window_start + rel;
        format!(
            " Commands {}/{} · ↑/↓ select · Tab fill ",
            abs + 1,
            panel.total
        )
    } else if panel.total == 0 {
        " Commands ".to_owned()
    } else {
        format!(
            " Commands 1–{}/{} · ↑/↓ select · Tab fill ",
            panel.total.min(panel.max_items),
            panel.total
        )
    };

    let primary = style(Role::Primary);
    let regular = primary.remove_modifier(Modifier::BOLD);
    let output = style(Role::Normal).remove_modifier(Modifier::BOLD);
    let muted = style(Role::Muted).remove_modifier(Modifier::BOLD);
    let warning = style(Role::Warning).remove_modifier(Modifier::BOLD);

    let mut rows = Vec::with_capacity(panel.notices.len() + panel.items.len().max(1));
    for notice in &panel.notices {
        rows.push(Line::styled(format!("  ! {notice}"), warning));
    }

    if let Some(empty) = panel.empty_message {
        let line_style = if empty.is_error { output } else { muted };
        rows.push(Line::styled(format!("  {}", empty.text), line_style));
        return RenderedPanel {
            rows,
            title,
            selected: None,
            panel_rows,
        };
    }

    for (index, item) in panel.items.iter().enumerate() {
        let matched = clamp_cursor(item.name, panel.prefix_len);
        let discouraged = matches!(item.recommendation, Recommendation::Invalid { .. });
        let (prefix_style, matched_style, rest_style, arg_style) = if discouraged {
            (muted, muted, muted, muted)
        } else {
            (output, primary, regular, output)
        };
        let mut spans = vec![
            Span::styled(
                if panel.selected_in_window == Some(index) {
                    "› "
                } else {
                    "  "
                },
                output,
            ),
            Span::styled(item.display_prefix, prefix_style),
            Span::styled(&item.name[..matched], matched_style),
            Span::styled(&item.name[matched..], rest_style),
        ];
        if !item.summary.is_empty() {
            spans.push(Span::styled(" ", arg_style));
            spans.push(Span::styled(item.summary, arg_style));
        }
        if let Some(alias_args) = item.alias_summary.filter(|args| !args.is_empty()) {
            spans.push(Span::styled(" ", arg_style));
            spans.push(Span::styled(alias_args, arg_style));
        }
        if let Some(description) = item.description {
            spans.push(Span::styled(
                if item.summary.is_empty() { " " } else { " · " },
                muted,
            ));
            spans.push(Span::styled(description, muted));
        }
        if let Recommendation::Invalid { reason } = &item.recommendation {
            spans.push(Span::styled(" · ! ", warning));
            spans.push(Span::styled(reason.clone(), warning));
        }
        rows.push(Line::from(spans));
    }

    if panel.items.is_empty() {
        rows.push(Line::styled("  No matching commands", muted));
    }

    RenderedPanel {
        rows,
        title,
        selected: panel.selected_in_window.map(|rel| rel + panel.notices.len()),
        panel_rows,
    }
}

fn render_arguments<'a>(panel: &ArgumentsPanel<'a>) -> RenderedPanel<'a> {
    let panel_rows = panel.max_items.saturating_add(1);
    let title = if panel.total == 0 {
        " Arguments ".to_owned()
    } else if let Some(rel) = panel.selected_in_window {
        let abs = panel.window_start + rel;
        format!(
            " Arguments {}/{} · ↑/↓ select · Tab fill ",
            abs + 1,
            panel.total
        )
    } else {
        format!(
            " Arguments 1–{}/{} · ↑/↓ select · Tab fill ",
            panel.total.min(panel.max_items),
            panel.total
        )
    };

    let primary = style(Role::Primary);
    let regular = primary.remove_modifier(Modifier::BOLD);
    let output = style(Role::Normal).remove_modifier(Modifier::BOLD);
    let muted = style(Role::Muted).remove_modifier(Modifier::BOLD);
    let warning = style(Role::Warning).remove_modifier(Modifier::BOLD);

    let mut header_spans = vec![
        Span::styled("  ", output),
        Span::styled(panel.command_prefix, output),
        Span::styled(panel.command_name, primary),
    ];
    if !panel.summary.is_empty() {
        header_spans.push(Span::styled(" ", output));
        header_spans.push(Span::styled(panel.summary, output));
    }
    if let Some(alias_args) = panel.alias_summary.filter(|args| !args.is_empty()) {
        header_spans.push(Span::styled(" ", output));
        header_spans.push(Span::styled(alias_args, output));
    }
    if let Some(desc) = panel.description {
        header_spans.push(Span::styled(
            if panel.summary.is_empty() { " " } else { " · " },
            muted,
        ));
        header_spans.push(Span::styled(desc, muted));
    }
    for text in &panel.header_warnings {
        header_spans.push(Span::styled(" · ! ", warning));
        header_spans.push(Span::styled(text.clone(), warning));
    }

    let mut rows = Vec::with_capacity(1 + panel.items.len());
    rows.push(Line::from(header_spans));

    for (index, candidate) in panel.items.iter().enumerate() {
        let mut spans = vec![Span::styled(
            if panel.selected_in_window == Some(index) {
                "› "
            } else {
                "  "
            },
            output,
        )];
        let matched = clamp_cursor(candidate.text.as_ref(), panel.prefix_len);
        match candidate.emphasis {
            Emphasis::Primary => {
                if matched > 0 {
                    spans.push(Span::styled(
                        candidate.text[..matched].to_owned(),
                        primary,
                    ));
                }
                if matched < candidate.text.len() {
                    spans.push(Span::styled(
                        candidate.text[matched..].to_owned(),
                        regular,
                    ));
                }
            }
            Emphasis::Normal => {
                spans.push(Span::styled(candidate.text.clone(), output));
            }
        }
        if let Some(desc) = &candidate.description {
            spans.push(Span::styled(" ", muted));
            spans.push(Span::styled(desc.clone(), muted));
        }
        rows.push(Line::from(spans));
    }

    RenderedPanel {
        rows,
        title,
        selected: panel.selected_in_window.map(|rel| rel + 1),
        panel_rows,
    }
}

fn render_input_title(
    heading: &'static str,
    input_context: Option<&str>,
    is_builtin: bool,
    diagnostics: &[Diagnostic],
    confirmation: Option<&ConfirmationInfo<'_>>,
    modifier: &'static str,
) -> Line<'static> {
    if let Some(confirm) = confirmation {
        return Line::styled(
            format!(
                " Confirm send ({}s) · {} · Enter again to send ",
                confirm.remaining_secs, confirm.reason
            ),
            style(Role::Warning),
        );
    }

    let heading_label = match input_context.filter(|ctx| !ctx.is_empty()) {
        Some(ctx) => format!("{heading} · {ctx}"),
        None => heading.to_owned(),
    };

    let first_danger = diagnostics
        .iter()
        .find(|diag| diag.kind == DiagnosticKind::Danger);
    let first_warning = diagnostics
        .iter()
        .find(|diag| diag.kind == DiagnosticKind::Warning);

    if let Some(danger) = first_danger {
        let send_note = if is_builtin {
            ""
        } else {
            " · Enter still sends"
        };
        let warning_suffix = first_warning
            .map(|warn| format!(" · {}", warn.message))
            .unwrap_or_default();
        return Line::styled(
            format!(
                " {heading_label} · {}{send_note}{warning_suffix} ",
                danger.message
            ),
            style(Role::Danger),
        );
    }

    if let Some(warning) = first_warning {
        return Line::styled(
            format!(" {heading_label} · {} ", warning.message),
            style(Role::Warning),
        );
    }

    if input_context.is_some_and(|ctx| !ctx.is_empty()) {
        Line::from(format!(" {heading_label} · {modifier}+↑/↓ switch "))
    } else {
        Line::from(format!(" {heading_label} "))
    }
}

fn render_input_content<'a>(draft: &'a str, diagnostics: &[Diagnostic]) -> Line<'a> {
    if diagnostics.is_empty() {
        return Line::from(Span::raw(draft));
    }

    let mut spans = Vec::new();
    let mut pos = 0;
    for diag in diagnostics {
        let start = diag.range.start.max(pos).min(draft.len());
        let end = diag.range.end.max(start).min(draft.len());
        if start == end || !draft.is_char_boundary(start) || !draft.is_char_boundary(end) {
            continue;
        }
        if start > pos {
            spans.push(Span::raw(&draft[pos..start]));
        }
        let highlight = match diag.kind {
            DiagnosticKind::Warning => style(Role::Warning).add_modifier(Modifier::REVERSED),
            DiagnosticKind::Danger => style(Role::Danger).add_modifier(Modifier::UNDERLINED),
        };
        spans.push(Span::styled(&draft[start..end], highlight));
        pos = end;
    }
    if pos < draft.len() {
        spans.push(Span::raw(&draft[pos..]));
    }
    Line::from(spans)
}
