//! Shared semantic styled-line representation rendered identically to Console (`ConsoleWriter`)
//! and Ratatui TUI (`ratatui::text::Line`).

use std::io::{self, Write};

use kacco_rich::Role;
use ratatui::text::{Line, Span};

use crate::{
    display::{console::ConsoleWriter, style::OutputStyle},
    theme::widgets::{loader as tui_loader, style as tui_style},
};

/// Semantic styling tone for a text segment shared across Console and TUI renderers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Tone {
    Plain,
    Role(Role),
    Loader(String),
}

/// One styled text segment inside a [`StyledLine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StyledSegment {
    pub(crate) text: String,
    pub(crate) tone: Tone,
}

impl StyledSegment {
    pub(crate) fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Plain,
        }
    }

    pub(crate) fn role(role: Role, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Role(role),
        }
    }

    pub(crate) fn loader(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Loader(id.into()),
        }
    }
}

/// One logical line of semantically styled text segments.
pub(crate) type StyledLine = Vec<StyledSegment>;

/// Writes semantic styled lines to a [`ConsoleWriter`] using `style`.
pub(crate) fn write_styled_lines(
    output: &mut ConsoleWriter<'_>,
    style: &OutputStyle,
    lines: &[StyledLine],
) -> io::Result<()> {
    for line in lines {
        for seg in line {
            match &seg.tone {
                Tone::Plain => write!(output, "{}", seg.text)?,
                Tone::Role(role) => {
                    let rendered = match role {
                        Role::Normal => style.normal(&seg.text),
                        Role::Primary => style.primary(&seg.text),
                        Role::Secondary => style.secondary(&seg.text),
                        Role::Muted => style.muted(&seg.text),
                        Role::Important => style.important(&seg.text),
                        Role::Success => style.success(&seg.text),
                        Role::Warning => style.warning(&seg.text),
                        Role::Danger => style.danger(&seg.text),
                        Role::Code => style.code(&seg.text),
                    };
                    write!(output, "{rendered}")?;
                }
                Tone::Loader(id) => write!(output, "{}", style.loader(id, &seg.text))?,
            }
        }
        writeln!(output)?;
    }
    Ok(())
}

/// Converts one [`StyledLine`] into an owned Ratatui [`Line`].
pub(crate) fn to_tui_line(line: StyledLine) -> Line<'static> {
    let spans: Vec<Span<'static>> = line
        .into_iter()
        .map(|seg| match seg.tone {
            Tone::Plain => Span::raw(seg.text),
            Tone::Role(role) => Span::styled(seg.text, tui_style(role)),
            Tone::Loader(id) => Span::styled(seg.text, tui_loader(&id)),
        })
        .collect();
    Line::from(spans)
}

/// Converts a sequence of [`StyledLine`]s into owned Ratatui [`Line`]s.
pub(crate) fn to_tui_lines(lines: Vec<StyledLine>) -> Vec<Line<'static>> {
    lines.into_iter().map(to_tui_line).collect()
}
