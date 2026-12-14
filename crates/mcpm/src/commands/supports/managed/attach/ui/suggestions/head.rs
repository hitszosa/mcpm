//! Top-level command-head splitter and atomic edit applier; never parses command arguments.

use std::ops::Range;

/// Maximum UTF-8 byte length permitted for an attach console input line.
pub(crate) const MAX_INPUT_BYTES: usize = 16 * 1024;

/// Clamps `cursor` downward to a valid UTF-8 character boundary within `0..=text.len()`.
pub(in super::super) fn clamp_cursor(text: &str, cursor: usize) -> usize {
    let mut pos = cursor.min(text.len());
    while pos > 0 && !text.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

/// Top-level split of an input draft into optional leading whitespace, command head, and raw tail.
pub(super) struct HeadSplit<'a> {
    pub cursor: usize,
    pub leading_ws: Option<Range<usize>>,
    pub kind: LineKind<'a>,
}

impl<'a> HeadSplit<'a> {
    /// Splits `draft` around its command head without tokenizing or interpreting the tail.
    pub fn parse(draft: &'a str, cursor: usize) -> Self {
        let cursor = clamp_cursor(draft, cursor);
        let trimmed = draft.trim_start();
        let ws_end = draft.len() - trimmed.len();
        let leading_ws = (ws_end > 0).then_some(0..ws_end);

        if trimmed.is_empty() {
            return Self {
                cursor,
                leading_ws,
                kind: LineKind::Blank,
            };
        }

        let is_builtin = draft.starts_with('@') && !draft.starts_with("@@");
        let leading_slash =
            (!is_builtin && trimmed.starts_with('/')).then_some(ws_end..ws_end + 1);
        let head_start = leading_slash.as_ref().map_or(ws_end, |range| range.end);
        let head_len = draft[head_start..]
            .find(char::is_whitespace)
            .unwrap_or(draft.len() - head_start);
        let head_end = head_start + head_len;
        let tail = &draft[head_end..];
        let tail_cursor = (cursor > head_end).then(|| cursor - head_end);

        Self {
            cursor,
            leading_ws,
            kind: LineKind::Command(CommandLine {
                is_builtin,
                leading_slash,
                head: &draft[head_start..head_end],
                head_range: head_start..head_end,
                tail,
                tail_offset: head_end,
                tail_cursor,
            }),
        }
    }
}

/// Classification of an input line after stripping leading whitespace.
pub(super) enum LineKind<'a> {
    Blank,
    Command(CommandLine<'a>),
}

/// Non-blank line partitioned cleanly into `[0..head_range.end]` (head) and `[tail_offset..]` (raw tail).
pub(super) struct CommandLine<'a> {
    pub is_builtin: bool,
    pub leading_slash: Option<Range<usize>>,
    pub head: &'a str,
    pub head_range: Range<usize>,
    pub tail: &'a str,
    pub tail_offset: usize,
    /// `None` when cursor is in the command-head region (`cursor <= head_range.end`).
    pub tail_cursor: Option<usize>,
}

impl<'a> CommandLine<'a> {
    /// Returns the portion of `head` before `cursor` when cursor is in the head region.
    pub fn head_prefix(&self, cursor: usize) -> &'a str {
        let len = cursor.saturating_sub(self.head_range.start).min(self.head.len());
        &self.head[..len]
    }
}

/// Atomic edit plan bound to a completion candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct EditPlan {
    /// Optional earlier prefix range to delete (e.g. disallowed leading `/`).
    /// Must satisfy `strip.end <= replace.start`.
    pub strip_prefix: Option<Range<usize>>,
    /// Byte range in `draft` replaced by `text` (may be zero-width for insertion).
    pub replace: Range<usize>,
    /// Final replacement text, including any trailing space required by context.
    pub text: String,
}

impl EditPlan {
    /// Formats replacement text with context-aware trailing space:
    /// - Followed by whitespace -> never add another space;
    /// - Followed by non-whitespace -> always add one space to avoid gluing tokens;
    /// - At end-of-line -> append space iff `append_at_eol`.
    pub fn format_replacement(base: &str, after_replace: &str, append_at_eol: bool) -> String {
        let needs_space = if after_replace.is_empty() {
            append_at_eol
        } else {
            !after_replace.starts_with(char::is_whitespace)
        };
        if needs_space {
            let mut text = String::with_capacity(base.len() + 1);
            text.push_str(base);
            text.push(' ');
            text
        } else {
            base.to_owned()
        }
    }

    /// Applies this edit plan atomically to `draft`, returning the new byte cursor on success.
    pub fn apply(&self, draft: &mut String, max_bytes: usize) -> Option<usize> {
        if self.replace.start > self.replace.end
            || self.replace.end > draft.len()
            || !draft.is_char_boundary(self.replace.start)
            || !draft.is_char_boundary(self.replace.end)
        {
            return None;
        }
        let stripped = if let Some(strip) = &self.strip_prefix {
            if strip.start > strip.end
                || strip.end > self.replace.start
                || !draft.is_char_boundary(strip.start)
                || !draft.is_char_boundary(strip.end)
            {
                return None;
            }
            strip.len()
        } else {
            0
        };
        let new_len = draft.len() - stripped - self.replace.len() + self.text.len();
        if new_len > max_bytes {
            return None;
        }
        draft.replace_range(self.replace.clone(), &self.text);
        if let Some(strip) = self.strip_prefix.clone() {
            draft.drain(strip);
        }
        Some(self.replace.start - stripped + self.text.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_head_and_raw_tail_across_cursor_and_unicode_boundaries() {
        let blank = HeadSplit::parse("   ", 2);
        assert_eq!(blank.leading_ws, Some(0..3));
        assert!(matches!(blank.kind, LineKind::Blank));

        // Double slash strips only one '/' so WorldEdit `//wand` retains head `/wand`.
        let worldedit = HeadSplit::parse("//wand arg", 3);
        let LineKind::Command(cmd) = worldedit.kind else {
            panic!("expected command");
        };
        assert_eq!(cmd.leading_slash, Some(0..1));
        assert_eq!(cmd.head, "/wand");
        assert_eq!(cmd.head_range, 1..6);
        assert_eq!(cmd.tail, " arg");
        assert_eq!(cmd.tail_offset, 6);
        assert_eq!(cmd.tail_cursor, None);
        assert_eq!(cmd.head_prefix(worldedit.cursor), "/w");

        // Mid-UTF-8 cursor bytes clamp safely down to the previous char boundary.
        // In "/sélection  規": '/' = 0, 's' = 1, 'é' = 2..4, 'l' = 4, '規' = 13..16.
        let utf8 = HeadSplit::parse("/sélection  規", 3);
        let LineKind::Command(cmd) = utf8.kind else {
            panic!("expected command");
        };
        assert_eq!(utf8.cursor, 2);
        assert_eq!(cmd.head_prefix(utf8.cursor), "s");
        assert_eq!(cmd.tail_cursor, None);

        let mid_cjk = HeadSplit::parse("/sélection  規", 14);
        assert_eq!(mid_cjk.cursor, 13);
        let LineKind::Command(cmd) = mid_cjk.kind else {
            panic!("expected command");
        };
        assert_eq!(cmd.tail_cursor, Some(2));

        let in_tail = HeadSplit::parse("  /gamerule  ra", 13);
        let LineKind::Command(cmd) = in_tail.kind else {
            panic!("expected command");
        };
        assert_eq!(in_tail.leading_ws, Some(0..2));
        assert_eq!(cmd.leading_slash, Some(2..3));
        assert_eq!(cmd.head, "gamerule");
        assert_eq!(cmd.tail, "  ra");
        assert_eq!(cmd.tail_cursor, Some(2));
    }

    #[test]
    fn edit_plan_applies_adjacent_and_multi_range_edits_and_enforces_limit() {
        // Velocity bare "/" -> strip 0..1 and insert at adjacent 1..1.
        let mut slash = "/".to_owned();
        let plan = EditPlan {
            strip_prefix: Some(0..1),
            replace: 1..1,
            text: "velocity ".to_owned(),
        };
        let cursor = plan.apply(&mut slash, MAX_INPUT_BYTES).unwrap();
        assert_eq!(slash, "velocity ");
        assert_eq!(cursor, slash.len());

        // Velocity strip + mid-line argument replacement preserves trailing tokens.
        let mut mid = "  /velocity  p  extra".to_owned();
        let plan = EditPlan {
            strip_prefix: Some(2..3),
            replace: 13..14,
            text: EditPlan::format_replacement("plugins", "  extra", false),
        };
        let cursor = plan.apply(&mut mid, MAX_INPUT_BYTES).unwrap();
        assert_eq!(mid, "  velocity  plugins  extra");
        assert_eq!(&mid[..cursor], "  velocity  plugins");

        // Inserting right before non-whitespace adds a separating space to avoid gluing tokens.
        assert_eq!(
            EditPlan::format_replacement("display_content_range", "true", false),
            "display_content_range "
        );

        // Max byte limit rejects oversized completion without mutating draft.
        let mut bounded = "ab".to_owned();
        let huge = EditPlan {
            strip_prefix: None,
            replace: 0..2,
            text: "x".repeat(10),
        };
        assert!(huge.apply(&mut bounded, 5).is_none());
        assert_eq!(bounded, "ab");
    }
}
