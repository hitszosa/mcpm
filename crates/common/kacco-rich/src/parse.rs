//! Runtime markup parser for [`Rich`], matching [`std::fmt::Display`] and `rich!` syntax without
//! compile-time format placeholders.

use crate::{Block, Rich, Role, Span};

/// Parses literal `rich!` markup into a [`Rich`] value.
///
/// Single `{` and `}` characters are treated as ordinary literals, while doubled escapes
/// (`` `` ``, `[[`, `]]`, `{{`, `}}`) unescape to single characters so `Rich::to_string()`
/// round-trips losslessly.
pub(crate) fn parse(source: &str) -> Result<Rich, ParseError> {
    let lines: Vec<Line> = source
        .split('\n')
        .enumerate()
        .map(|(line, text)| {
            text.trim_end_matches('\r')
                .chars()
                .enumerate()
                .map(|(column, ch)| {
                    (
                        ch,
                        Pos {
                            line: line + 1,
                            column: column + 1,
                        },
                    )
                })
                .collect()
        })
        .collect();

    let (Some(first), Some(last)) = (
        lines.iter().position(|line| !is_blank(line)),
        lines.iter().rposition(|line| !is_blank(line)),
    ) else {
        return Err(ParseError::new(
            Pos { line: 1, column: 1 },
            "the text is empty",
        ));
    };

    let indent = lines[first..=last]
        .iter()
        .filter(|line| !is_blank(line))
        .map(leading_whitespace)
        .min()
        .unwrap_or(0);

    let mut groups: Vec<Vec<Line>> = vec![Vec::new()];
    for line in &lines[first..=last] {
        if is_blank(line) {
            if !groups.last().is_some_and(Vec::is_empty) {
                groups.push(Vec::new());
            }
        } else {
            groups
                .last_mut()
                .expect("groups starts non-empty")
                .push(line[indent..].to_vec());
        }
    }
    groups.retain(|group| !group.is_empty());

    let blocks = groups
        .into_iter()
        .map(parse_block)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Rich::__from_blocks(blocks))
}

fn parse_block(group: Vec<Line>) -> Result<Block, ParseError> {
    let block_pos = group[0][0].1;
    let quoted = group.iter().filter(|line| starts_with(line, "> ")).count();
    let (base, group): (Role, Vec<(Pos, Line)>) = if quoted == group.len() {
        (
            Role::Muted,
            group
                .into_iter()
                .map(|line| {
                    let pos = line[0].1;
                    (pos, line[2..].to_vec())
                })
                .collect(),
        )
    } else if quoted == 0 {
        (
            Role::Normal,
            group
                .into_iter()
                .map(|line| {
                    let pos = line[0].1;
                    (pos, line)
                })
                .collect(),
        )
    } else {
        let offender = group
            .iter()
            .find(|line| starts_with(line, "> ") != starts_with(&group[0], "> "))
            .expect("a mixed block has an offending line");
        return Err(ParseError::new(
            offender[0].1,
            "a block must either start every line with `> ` or none of them",
        ));
    };

    if !starts_with(&group[0].1, "- ") {
        if let Some((pos, line)) = group[1..].iter().find(|(_, line)| starts_with(line, "- ")) {
            let marker_pos = line.first().map_or(*pos, |&(_, p)| p);
            return Err(ParseError::new(
                marker_pos,
                "a line starting with `- ` inside a paragraph is ambiguous; separate the list with a blank line",
            ));
        }
        let lines: Vec<Line> = group.into_iter().map(|(_, line)| line).collect();
        let spans = parse_inline(&join(lines), base)?;
        if spans.is_empty() {
            return Err(ParseError::new(block_pos, "a block must not be empty"));
        }
        return Ok(Block::Paragraph(spans));
    }

    let mut items: Vec<(Pos, Vec<Line>)> = Vec::new();
    for (line_pos, line) in group {
        if starts_with(&line, "- ") {
            items.push((line[0].1, vec![line[2..].to_vec()]));
        } else if leading_whitespace(&line) >= 2 {
            items
                .last_mut()
                .expect("a list starts with an item")
                .1
                .push(line);
        } else {
            let err_pos = line.first().map_or(line_pos, |&(_, pos)| pos);
            return Err(ParseError::new(
                err_pos,
                "a list item continuation must be indented by at least 2 spaces",
            ));
        }
    }

    let mut parsed_items = Vec::with_capacity(items.len());
    for (item_pos, item_lines) in items {
        let spans = parse_inline(&join(item_lines), base)?;
        if spans.is_empty() {
            return Err(ParseError::new(item_pos, "a list item must not be empty"));
        }
        parsed_items.push(spans);
    }
    Ok(Block::List(parsed_items))
}

/// Joins lines with one space; leading and trailing whitespace of each line is dropped.
fn join(lines: Vec<Line>) -> Line {
    let mut joined: Line = Vec::new();
    for line in lines {
        let start = leading_whitespace(&line);
        let end = line
            .iter()
            .rposition(|(ch, _)| !ch.is_whitespace())
            .map_or(start, |index| index + 1);
        let trimmed = &line[start.min(end)..end];
        if let Some(&(_, pos)) = trimmed.first() {
            if !joined.is_empty() {
                joined.push((' ', pos));
            }
            joined.extend_from_slice(trimmed);
        }
    }
    joined
}

/// Splits one paragraph or list item into role spans, resolving escapes and role markers.
fn parse_inline(cells: &[Cell], base: Role) -> Result<Vec<Span>, ParseError> {
    let mut builder = Builder::new(base);
    let mut code: Option<Pos> = None;
    let mut marker: Option<Pos> = None;
    let mut index = 0;

    while index < cells.len() {
        let (ch, pos) = cells[index];
        let next = cells.get(index + 1).map(|&(next, _)| next);
        match ch {
            '`' | '{' | '}' | '[' | ']' if next == Some(ch) => {
                builder.literal(ch);
                index += 2;
            }
            '`' if code.is_some() => {
                code = None;
                builder.switch(builder.outer);
                index += 1;
            }
            '`' => {
                if marker.is_some() {
                    return Err(ParseError::new(
                        pos,
                        "code spans cannot appear inside a `[text](role)` marker",
                    ));
                }
                code = Some(pos);
                builder.switch(Role::Code);
                index += 1;
            }
            '[' if code.is_none() => {
                if marker.is_some() {
                    return Err(ParseError::new(pos, "role markers cannot be nested"));
                }
                marker = Some(pos);
                // The role is only known at `](role)`; collect into a pending span.
                builder.switch(Role::Normal);
                index += 1;
            }
            ']' if code.is_none() => {
                let Some(open) = marker.take() else {
                    return Err(ParseError::new(
                        pos,
                        "unmatched `]`; write `]]` for a literal bracket",
                    ));
                };
                if cells.get(index + 1).map(|&(ch, _)| ch) != Some('(') {
                    return Err(ParseError::new(
                        pos,
                        "`[text]` must be followed by `(role)`; write `[[`/`]]` for literal brackets",
                    ));
                }
                let Some(length) = cells[index + 2..].iter().position(|&(ch, _)| ch == ')') else {
                    return Err(ParseError::new(pos, "unclosed `(role)`"));
                };
                let name: String = cells[index + 2..index + 2 + length]
                    .iter()
                    .map(|&(ch, _)| ch)
                    .collect();
                let Some(role) = Role::from_marker(&name) else {
                    return Err(ParseError::new(
                        cells[index + 1].1,
                        format!(
                            "unknown role `{name}`; expected primary, secondary, important, muted, success, warning or danger"
                        ),
                    ));
                };
                if !builder.close_marker(role) {
                    return Err(ParseError::new(
                        open,
                        "a `[text](role)` marker must not be empty",
                    ));
                }
                index += length + 3;
            }
            ch => {
                builder.literal(ch);
                index += 1;
            }
        }
    }

    if let Some(pos) = code {
        return Err(ParseError::new(
            pos,
            "unclosed code span; write two backticks for a literal backtick",
        ));
    }
    if let Some(pos) = marker {
        return Err(ParseError::new(
            pos,
            "unclosed `[`; write `[[` for a literal bracket",
        ));
    }
    Ok(builder.finish())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pos {
    line: usize,
    column: usize,
}

type Cell = (char, Pos);
type Line = Vec<Cell>;

/// Accumulates literal characters and merges adjacent spans sharing a role.
struct Builder {
    spans: Vec<Span>,
    text: String,
    role: Role,
    outer: Role,
}

impl Builder {
    fn new(outer: Role) -> Self {
        Self {
            spans: Vec::new(),
            text: String::new(),
            role: outer,
            outer,
        }
    }

    fn literal(&mut self, ch: char) {
        self.text.push(ch);
    }

    fn switch(&mut self, role: Role) {
        self.flush_span();
        self.role = role;
    }

    fn close_marker(&mut self, role: Role) -> bool {
        if self.text.is_empty() {
            return false;
        }
        self.role = role;
        self.switch(self.outer);
        true
    }

    fn flush_span(&mut self) {
        if self.text.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.text);
        match self.spans.last_mut() {
            Some(last) if last.role == self.role => last.text.push_str(&text),
            _ => self.spans.push(Span {
                role: self.role,
                text,
            }),
        }
    }

    fn finish(mut self) -> Vec<Span> {
        self.flush_span();
        self.spans
    }
}

fn is_blank(line: &Line) -> bool {
    line.iter().all(|(ch, _)| ch.is_whitespace())
}

fn leading_whitespace(line: &Line) -> usize {
    line.iter().take_while(|(ch, _)| ch.is_whitespace()).count()
}

fn starts_with(line: &Line, prefix: &str) -> bool {
    let mut cells = line.iter();
    prefix
        .chars()
        .all(|expected| cells.next().is_some_and(|&(ch, _)| ch == expected))
}

/// Failure to parse [`Rich`] markup at runtime, with 1-based line and column coordinates.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid rich text at line {line}, column {column}: {message}")]
pub struct ParseError {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl ParseError {
    fn new(pos: Pos, message: impl Into<String>) -> Self {
        Self {
            line: pos.line,
            column: pos.column,
            message: message.into(),
        }
    }
}
