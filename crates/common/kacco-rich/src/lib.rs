//! Style-free rich text shared by kacco and frontend crates: semantic roles, blocks, `rich!`, and
//! runtime markup parsing.
//!
//! [`Rich`] describes what a piece of text means (a command, a success, a warning), never how it
//! looks. Frontends map each [`Role`] to colors and decide wrapping, labels and indentation.
//! Build compile-time values with [`rich!`] or parse runtime markup via [`std::str::FromStr`].

// Lets `rich!` expansions, which name `::kacco_rich`, compile inside this crate.
extern crate self as kacco_rich;

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

pub use kacco_rich_macros::rich;

mod parse;
pub use parse::ParseError;

/// Semantic text: paragraphs and lists of role spans.
///
/// `Display` prints the plain text in `rich!` markup, so a logged value can be pasted back into
/// source or parsed back via [`FromStr`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rich {
    blocks: Vec<Block>,
}

impl Rich {
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// Appends the blocks of `other`, for text that depends on runtime conditions.
    pub fn extend(&mut self, other: Rich) {
        self.blocks.extend(other.blocks);
    }

    /// Entry point of the `rich!` macro; not a general constructor.
    #[doc(hidden)]
    pub fn __from_blocks(blocks: Vec<Block>) -> Self {
        Self { blocks }
    }
}

impl FromStr for Rich {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        parse::parse(s)
    }
}

impl fmt::Display for Rich {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, block) in self.blocks.iter().enumerate() {
            if index > 0 {
                output.write_str("\n\n")?;
            }
            let (items, bullet): (Vec<&[Span]>, &str) = match block {
                Block::Paragraph(spans) => (vec![spans], ""),
                Block::List(items) => (items.iter().map(Vec::as_slice).collect(), "- "),
            };
            // `> ` blocks are the only way to write Muted without markers; prefer them when the
            // block has no Normal text, so the output reads like the source.
            let muted = !items
                .iter()
                .copied()
                .flatten()
                .any(|span| span.role == Role::Normal);
            let (quote, base) = if muted {
                ("> ", Role::Muted)
            } else {
                ("", Role::Normal)
            };
            for (line, spans) in items.into_iter().enumerate() {
                if line > 0 {
                    output.write_str("\n")?;
                }
                write!(output, "{quote}{bullet}")?;
                for span in spans {
                    match span.role {
                        role if role == base => output.write_str(&escape(&span.text))?,
                        Role::Code => write!(output, "`{}`", escape(&span.text))?,
                        role => write!(output, "[{}]({})", escape(&span.text), role.marker())?,
                    }
                }
            }
        }
        Ok(())
    }
}

/// Serde adapter serializing [`Rich`] as its `Display` markup string and deserializing via [`FromStr`].
pub mod serde_markup {
    use std::str::FromStr;

    use serde::{Deserialize, Deserializer, Serializer};

    use crate::Rich;

    pub fn serialize<S: Serializer>(value: &Rich, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&value.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Rich, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Rich::from_str(&raw).map_err(serde::de::Error::custom)
    }
}

/// Serde adapter for `Option<Rich>` serializing as markup strings and deserializing via [`FromStr`].
pub mod option_serde_markup {
    use std::str::FromStr;

    use serde::{Deserialize, Deserializer, Serializer};

    use crate::Rich;

    pub fn serialize<S: Serializer>(
        value: &Option<Rich>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(rich) => serializer.serialize_some(&rich.to_string()),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Rich>, D::Error> {
        let raw = Option::<String>::deserialize(deserializer)?;
        raw.map(|text| Rich::from_str(&text).map_err(serde::de::Error::custom))
            .transpose()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Block {
    /// One wrapped paragraph.
    Paragraph(Vec<Span>),
    /// Bullet items, each wrapped with a hanging indent.
    List(Vec<Vec<Span>>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub role: Role,
    pub text: String,
}

/// What a span means; frontends own the mapping to styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Role {
    /// Body text.
    Normal,
    /// Command, path, file name or configuration key.
    Code,
    /// Key value or default choice.
    Primary,
    /// Count or secondary value.
    Secondary,
    /// Emphasized text.
    Important,
    /// Background or optional detail.
    Muted,
    Success,
    Warning,
    Danger,
}

impl Role {
    /// Markup spelling inside `[text](role)`; `Normal` and `Code` have their own syntax.
    pub fn marker(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Code => "code",
            Self::Primary => "primary",
            Self::Secondary => "secondary",
            Self::Important => "important",
            Self::Muted => "muted",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Danger => "danger",
        }
    }

    /// Parses a `[text](role)` marker name; excludes `normal` and `code` which have dedicated syntax.
    pub(crate) fn from_marker(name: &str) -> Option<Self> {
        Some(match name {
            "primary" => Self::Primary,
            "secondary" => Self::Secondary,
            "important" => Self::Important,
            "muted" => Self::Muted,
            "success" => Self::Success,
            "warning" => Self::Warning,
            "danger" => Self::Danger,
            _ => return None,
        })
    }
}

/// Doubles every markup character so plain text survives a round trip through `rich!` / `FromStr`.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '`' | '{' | '}' | '[' | ']') {
            escaped.push(ch);
        }
        escaped.push(ch);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::{Block, Rich, Role, Span};

    #[test]
    fn display_and_from_str_round_trip_losslessly() {
        let path = "a`b[c]{d}";
        let value = crate::rich!(
            "
            [Removed](success) `{path}` {{now}} [[x]].

            > - one [two](danger)
            > - `three`
            >   continued
            "
        );
        let rendered = value.to_string();
        assert_eq!(
            rendered,
            "[Removed](success) `a``b[[c]]{{d}}` {{now}} [[x]].\n\n> - one [two](danger)\n> - `three` continued"
        );
        let parsed = Rich::from_str(&rendered).unwrap();
        assert_eq!(parsed, value);

        // Single braces are accepted literally in runtime markup, and Display -> FromStr stays lossless.
        let literal_braces = Rich::from_str("Mirror {v2} by [Host](primary)").unwrap();
        assert_eq!(
            literal_braces.blocks(),
            &[Block::Paragraph(vec![
                Span {
                    role: Role::Normal,
                    text: "Mirror {v2} by ".into(),
                },
                Span {
                    role: Role::Primary,
                    text: "Host".into(),
                },
            ])]
        );
        assert_eq!(
            Rich::from_str(&literal_braces.to_string()).unwrap(),
            literal_braces
        );
    }

    #[test]
    fn from_str_reports_positions_for_invalid_markup() {
        let empty = Rich::from_str("  \n\t\n").unwrap_err();
        assert_eq!((empty.line, empty.column), (1, 1));
        assert!(empty.message.contains("empty"));

        let unclosed_code = Rich::from_str("ok\nhi `oops").unwrap_err();
        assert_eq!((unclosed_code.line, unclosed_code.column), (2, 4));
        assert!(unclosed_code.message.contains("unclosed code span"));

        let unclosed_bracket = Rich::from_str("a [unclosed").unwrap_err();
        assert_eq!((unclosed_bracket.line, unclosed_bracket.column), (1, 3));
        assert!(unclosed_bracket.message.contains("unclosed `[`"));

        let unknown_role = Rich::from_str("x [a](code)").unwrap_err();
        assert_eq!((unknown_role.line, unknown_role.column), (1, 6));
        assert!(unknown_role.message.contains("unknown role `code`"));

        let mixed_quote = Rich::from_str("> a\nb").unwrap_err();
        assert_eq!((mixed_quote.line, mixed_quote.column), (2, 1));
        assert!(mixed_quote.message.contains("> "));

        let bad_list = Rich::from_str("- a\nb").unwrap_err();
        assert_eq!((bad_list.line, bad_list.column), (2, 1));
        assert!(bad_list.message.contains("indented"));
    }
}
