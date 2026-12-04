//! Rich text rendering into Clap [`StyledStr`] using the active semantic theme.
//!
//! Styles are encoded with [`clap::builder::styling::Style`] so Clap and `anstream` preserve
//! colors on interactive terminals and strip them cleanly in `--raw`, `NO_COLOR`, redirected
//! output, and `debug all-help` without adding backticks around [`Role::Code`].

use std::fmt::{self, Write as _};

use clap::builder::StyledStr;
use mcpm_rich::{Block, Rich, Role, Span};

use crate::{display::style::text, theme};

const MIN_WRAP_WIDTH: usize = 40;
const MAX_WRAP_WIDTH: usize = 100;

/// Multi-section `after_help` builder backed by [`Rich`] blocks and the active theme.
pub(crate) struct Help {
    rendered: StyledStr,
    has_sections: bool,
}

impl Help {
    pub(crate) fn new() -> Self {
        Self {
            rendered: StyledStr::new(),
            has_sections: false,
        }
    }

    /// Appends a heading styled like Clap's `Usage:`/`Options:` headers followed by a 2-space
    /// indented body.
    pub(crate) fn section(&mut self, heading: &str, body: &Rich) -> &mut Self {
        if self.has_sections {
            self.rendered.push_str("\n\n");
        }
        self.has_sections = true;
        let styles = theme::get().clap_styles();
        let header = styles.get_header();
        let heading = heading.trim_end_matches(':');
        let _ = write!(
            self.rendered,
            "{}{heading}:{}\n",
            header.render(),
            header.render_reset()
        );
        append_blocks(&mut self.rendered, body, "  ");
        self
    }

    pub(crate) fn finish(self) -> StyledStr {
        self.rendered
    }
}

/// Renders inline rich text without hard line breaks for Clap `about` and argument `help`.
pub(crate) fn inline(value: &Rich) -> StyledStr {
    let mut rendered = StyledStr::new();
    let mut first = true;
    for block in value.blocks() {
        match block {
            Block::Paragraph(content) => {
                if !first {
                    rendered.push_str(" ");
                }
                first = false;
                write_spans(&mut rendered, content);
            }
            Block::List(items) => {
                for content in items {
                    if !first {
                        rendered.push_str(" ");
                    }
                    first = false;
                    write_spans(&mut rendered, content);
                }
            }
        }
    }
    rendered
}

/// Renders wrapped paragraphs and bullet lists for standalone `after_help` or `long_about`.
#[allow(dead_code)]
pub(crate) fn block(value: &Rich) -> StyledStr {
    let mut rendered = StyledStr::new();
    append_blocks(&mut rendered, value, "");
    rendered
}

fn append_blocks(output: &mut StyledStr, value: &Rich, indent: &str) {
    let width = textwrap::termwidth().clamp(MIN_WRAP_WIDTH, MAX_WRAP_WIDTH);
    let base = textwrap::Options::new(width).word_splitter(textwrap::WordSplitter::NoHyphenation);
    let paragraph = base.clone().initial_indent(indent).subsequent_indent(indent);
    let bullet = format!("{indent}- ");
    let continuation = format!("{indent}  ");
    let item = base
        .initial_indent(&bullet)
        .subsequent_indent(&continuation);

    for (index, block) in value.blocks().iter().enumerate() {
        if index > 0 {
            output.push_str("\n\n");
        }
        match block {
            Block::Paragraph(content) => {
                if content.len() == 1 && content[0].role == Role::Code {
                    // Copyable commands must not acquire hard line breaks inside arguments.
                    output.push_str(indent);
                    write_spans(output, content);
                } else {
                    append_wrapped(output, &format_spans(content), &paragraph);
                }
            }
            Block::List(items) => {
                for (item_index, content) in items.iter().enumerate() {
                    if item_index > 0 {
                        output.push_str("\n");
                    }
                    append_wrapped(output, &format_spans(content), &item);
                }
            }
        }
    }
}

fn append_wrapped(output: &mut StyledStr, line: &str, options: &textwrap::Options<'_>) {
    for (index, wrapped) in textwrap::wrap(line, options).into_iter().enumerate() {
        if index > 0 {
            output.push_str("\n");
        }
        output.push_str(&wrapped);
    }
}

fn format_spans(content: &[Span]) -> String {
    let mut rendered = String::new();
    write_spans(&mut rendered, content);
    rendered
}

fn write_spans(output: &mut impl fmt::Write, content: &[Span]) {
    for span in content {
        if span.text.is_empty() {
            continue;
        }
        let style = theme::clap_role(span.role);
        let value = text(&span.text);
        let _ = write!(output, "{}{value}{}", style.render(), style.render_reset());
    }
}
