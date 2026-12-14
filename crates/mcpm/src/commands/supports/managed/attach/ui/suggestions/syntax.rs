//! Command-tail syntax abstraction: polymorphic [`TailParser`] implementations (free, zero-arg,
//! or structured positional grammar) and reusable [`ArgContext`] combinators.

use super::head::clamp_cursor;
use std::{borrow::Cow, ops::Range};

const BOOLEAN_VALUES: &[&str] = &["true", "false"];

/// Severity and visual style category for an input diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DiagnosticKind {
    /// Advisory yellow reversed highlight (e.g. leading whitespace).
    Warning,
    /// Advisory red underlined highlight (e.g. disallowed `/`, invalid arguments).
    Danger,
}

/// Non-blocking input diagnostic tied to a byte range within the inspected slice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Diagnostic {
    pub range: Range<usize>,
    pub kind: DiagnosticKind,
    pub message: Cow<'static, str>,
}

impl Diagnostic {
    pub fn warning(range: Range<usize>, message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            range,
            kind: DiagnosticKind::Warning,
            message: message.into(),
        }
    }

    pub fn danger(range: Range<usize>, message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            range,
            kind: DiagnosticKind::Danger,
            message: message.into(),
        }
    }
}

/// Visual emphasis for a completion candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Emphasis {
    Primary,
    Normal,
}

/// One completion candidate produced by a [`TailParser`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choice<'a> {
    pub text: Cow<'a, str>,
    pub description: Option<Cow<'a, str>>,
    pub emphasis: Emphasis,
    /// Whether accepting this candidate at end-of-line appends a trailing space.
    pub append_space: bool,
}

impl<'a> Choice<'a> {
    pub fn new(text: impl Into<Cow<'a, str>>, emphasis: Emphasis) -> Self {
        Self {
            text: text.into(),
            description: None,
            emphasis,
            append_space: false,
        }
    }

    pub fn primary(text: impl Into<Cow<'a, str>>) -> Self {
        Self::new(text, Emphasis::Primary)
    }

    pub fn desc(mut self, description: impl Into<Cow<'a, str>>) -> Self {
        let desc = description.into();
        self.description = (!desc.is_empty()).then_some(desc);
        self
    }

    pub fn space(mut self, append_space: bool) -> Self {
        self.append_space = append_space;
        self
    }

    /// Re-borrows an owned/static choice without cloning its underlying string.
    pub(super) fn borrowed(&self) -> Choice<'_> {
        Choice {
            text: Cow::Borrowed(self.text.as_ref()),
            description: self.description.as_deref().map(Cow::Borrowed),
            emphasis: self.emphasis,
            append_space: self.append_space,
        }
    }
}

/// Raw tail input handed to a command's [`TailParser`]; all offsets are relative to `tail`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TailInput<'a> {
    pub tail: &'a str,
    /// Byte offset inside `tail` when cursor is past the command head; `None` in head mode.
    pub cursor: Option<usize>,
}

/// Completion candidates for the active tail position; `replace` is relative to `tail`.
pub(crate) struct TailCompletion<'a> {
    pub prefix: &'a str,
    pub replace: Range<usize>,
    pub candidates: Vec<Choice<'a>>,
}

/// Result produced by a [`TailParser`]; all byte ranges are relative to `tail`.
#[derive(Default)]
pub(crate) struct TailOutput<'a> {
    pub diagnostics: Vec<Diagnostic>,
    pub completion: Option<TailCompletion<'a>>,
}

/// Universal contract for parsing, diagnosing, and completing everything after a command head.
pub(crate) trait TailParser: Send + Sync {
    /// Usage summary shown after the command name (e.g. `"<type> <value>"`, `"[reason]"`).
    fn summary(&self) -> &str;

    /// Whether completing the command head at end-of-line appends a space to enter the tail.
    fn space_after_head(&self) -> bool {
        true
    }

    /// Whether the command's [`super::ValidityPolicy`] applies only when no argument token is
    /// provided (e.g. `@stop [subserver]` checks current focus without args, but targets another
    /// subserver when an argument is typed).
    fn focus_validity_only_without_args(&self) -> bool {
        false
    }

    /// Evaluates the raw command tail and optional cursor position within it.
    fn parse<'a>(&'a self, input: TailInput<'a>) -> TailOutput<'a>;
}

/// Unified command syntax handle wrapping any [`TailParser`].
pub(crate) struct Syntax(Box<dyn TailParser>);

impl Syntax {
    /// Free-text / unchecked command tail: displays `summary`, never tokenizes or errors.
    pub fn free(summary: impl Into<Cow<'static, str>>) -> Self {
        Self(Box::new(FreeTail {
            summary: summary.into(),
        }))
    }

    /// Strict zero-argument command tail: no trailing space on head completion, flags any extra text.
    pub fn no_args() -> Self {
        Self(Box::new(NoArgsTail))
    }

    /// Non-strict single-slot first-argument enum hints with open tail.
    pub(super) fn enum_hints(
        summary: impl Into<Cow<'static, str>>,
        choices: Vec<Choice<'static>>,
    ) -> Self {
        Self::structured(summary, EnumHints { choices })
    }

    /// Structured whitespace-delimited positional argument grammar.
    pub fn structured(
        summary: impl Into<Cow<'static, str>>,
        grammar: impl ArgGrammar + 'static,
    ) -> Self {
        Self(Box::new(StructuredTail {
            summary: summary.into(),
            grammar,
        }))
    }

    pub(super) fn summary(&self) -> &str {
        self.0.summary()
    }

    pub(super) fn space_after_head(&self) -> bool {
        self.0.space_after_head()
    }

    pub(super) fn focus_validity_only_without_args(&self) -> bool {
        self.0.focus_validity_only_without_args()
    }

    pub(super) fn parse<'a>(&'a self, input: TailInput<'a>) -> TailOutput<'a> {
        self.0.parse(input)
    }
}

/// Grammar evaluated over whitespace-tokenized positional arguments by [`StructuredTail`].
pub(crate) trait ArgGrammar: Send + Sync {
    fn space_after_head(&self) -> bool {
        true
    }

    fn focus_validity_only_without_args(&self) -> bool {
        false
    }

    fn evaluate<'a>(&'a self, ctx: &mut ArgContext<'a>);
}

/// Cursor-aware context and combinators for structured positional [`ArgGrammar`] implementations.
pub(crate) struct ArgContext<'a> {
    tail: &'a str,
    cursor: Option<usize>,
    args: Vec<ArgToken<'a>>,
    active: Option<ActiveArg>,
    output: TailOutput<'a>,
}

impl<'a> ArgContext<'a> {
    fn new(input: TailInput<'a>) -> Self {
        let clamped_cursor = input.cursor.map(|c| clamp_cursor(input.tail, c));
        let (args, active) = tokenize_tail(input.tail, clamped_cursor);
        Self {
            tail: input.tail,
            cursor: clamped_cursor,
            args,
            active,
            output: TailOutput::default(),
        }
    }

    fn finish(self) -> TailOutput<'a> {
        self.output
    }

    /// True when `args[slot]` is the final token on the line and has no trailing whitespace.
    ///
    /// Keeping this independent of cursor position avoids flashing errors on an in-progress
    /// prefix simply because the user moved the cursor back to edit an earlier token.
    pub fn is_in_progress(&self, slot: usize) -> bool {
        self.args
            .get(slot)
            .is_some_and(|token| !token.has_trailing_ws && slot + 1 == self.args.len())
    }

    pub fn diagnose(&mut self, diagnostic: Diagnostic) {
        self.output.diagnostics.push(diagnostic);
    }

    /// Non-strict enumeration at `slot`: populates completions when active, returns the matched
    /// token slice if `args[slot]` exactly matches one of `choices`.
    pub fn suggest_enum<I>(&mut self, slot: usize, choices: I) -> Option<&'a str>
    where
        I: IntoIterator<Item = Choice<'a>>,
    {
        self.match_enum(slot, choices, None)
    }

    /// Strict enumeration at `slot`: populates completions when active, emits `unknown_message`
    /// when `args[slot]` is neither an exact match nor an in-progress valid prefix.
    pub fn expect_enum<I>(
        &mut self,
        slot: usize,
        choices: I,
        unknown_message: &'static str,
    ) -> Option<&'a str>
    where
        I: IntoIterator<Item = Choice<'a>>,
    {
        self.match_enum(slot, choices, Some(unknown_message))
    }

    /// Strict `true | false` argument at `slot`. Returns `true` when `args[slot]` is valid.
    pub fn check_bool(&mut self, slot: usize) -> bool {
        self.expect_enum(
            slot,
            BOOLEAN_VALUES.iter().copied().map(Choice::primary),
            "Expected true or false",
        )
        .is_some()
    }

    /// Strict signed 64-bit integer argument at `slot` (no game-specific range checks).
    /// Returns `true` when `args[slot]` parses as `i64`.
    pub fn check_i64(&mut self, slot: usize) -> bool {
        let Some(token) = self.args.get(slot) else {
            return false;
        };
        if token.text.parse::<i64>().is_ok() {
            return true;
        }
        if token.text == "-" && self.is_in_progress(slot) {
            return false;
        }
        self.diagnose(Diagnostic::danger(
            token.range.clone(),
            "Expected a signed 64-bit integer",
        ));
        false
    }

    /// Emits `Unexpected extra argument` covering `args[from_slot..]` if any trailing tokens exist.
    pub fn forbid_extra_args(&mut self, from_slot: usize) {
        if let (Some(first), Some(last)) = (self.args.get(from_slot), self.args.last()) {
            self.diagnose(Diagnostic::danger(
                first.range.start..last.range.end,
                "Unexpected extra argument",
            ));
        }
    }

    fn match_enum<I>(
        &mut self,
        slot: usize,
        choices: I,
        strict_message: Option<&'static str>,
    ) -> Option<&'a str>
    where
        I: IntoIterator<Item = Choice<'a>>,
    {
        let all: Vec<Choice<'a>> = choices.into_iter().collect();

        if let Some(active) = self.active
            && active.index == slot
        {
            let (prefix, replace) = match active.editing_prefix {
                Some(len) => {
                    let token = &self.args[slot];
                    (&token.text[..len], token.range.clone())
                }
                None => {
                    let pos = self.cursor.unwrap_or(self.tail.len());
                    ("", pos..pos)
                }
            };
            let matched = rank_choices(&all, prefix);
            self.output.completion = Some(TailCompletion {
                prefix,
                replace,
                candidates: matched,
            });
        }

        let token = self.args.get(slot)?;
        if all.iter().any(|choice| choice.text.as_ref() == token.text) {
            return Some(token.text);
        }

        if let Some(message) = strict_message {
            let prefix_valid = all
                .iter()
                .any(|choice| choice.text.starts_with(token.text));
            if !(self.is_in_progress(slot) && prefix_valid) {
                self.diagnose(Diagnostic::danger(token.range.clone(), message));
            }
        }
        None
    }
}

struct FreeTail {
    summary: Cow<'static, str>,
}

impl TailParser for FreeTail {
    fn summary(&self) -> &str {
        self.summary.as_ref()
    }

    fn parse<'a>(&'a self, _input: TailInput<'a>) -> TailOutput<'a> {
        TailOutput::default()
    }
}

struct NoArgsTail;

impl TailParser for NoArgsTail {
    fn summary(&self) -> &str {
        ""
    }

    fn space_after_head(&self) -> bool {
        false
    }

    fn parse<'a>(&'a self, input: TailInput<'a>) -> TailOutput<'a> {
        let start = input.tail.len() - input.tail.trim_start().len();
        let end = input.tail.trim_end().len();
        let mut output = TailOutput::default();
        if start < end {
            output.diagnostics.push(Diagnostic::danger(
                start..end,
                "Unexpected extra argument",
            ));
        }
        output
    }
}

struct StructuredTail<G> {
    summary: Cow<'static, str>,
    grammar: G,
}

impl<G: ArgGrammar> TailParser for StructuredTail<G> {
    fn summary(&self) -> &str {
        self.summary.as_ref()
    }

    fn space_after_head(&self) -> bool {
        self.grammar.space_after_head()
    }

    fn focus_validity_only_without_args(&self) -> bool {
        self.grammar.focus_validity_only_without_args()
    }

    fn parse<'a>(&'a self, input: TailInput<'a>) -> TailOutput<'a> {
        let mut ctx = ArgContext::new(input);
        self.grammar.evaluate(&mut ctx);
        ctx.finish()
    }
}

struct EnumHints {
    choices: Vec<Choice<'static>>,
}

impl ArgGrammar for EnumHints {
    fn evaluate<'a>(&'a self, ctx: &mut ArgContext<'a>) {
        ctx.suggest_enum(0, self.choices.iter().map(Choice::borrowed));
    }
}

struct ArgToken<'a> {
    text: &'a str,
    range: Range<usize>,
    has_trailing_ws: bool,
}

#[derive(Clone, Copy)]
struct ActiveArg {
    index: usize,
    editing_prefix: Option<usize>,
}

fn rank_choices<'a>(choices: &[Choice<'a>], prefix: &str) -> Vec<Choice<'a>> {
    let mut exact = Vec::new();
    let mut rest = Vec::new();
    for choice in choices {
        if !choice.text.starts_with(prefix) {
            continue;
        }
        if choice.text.as_ref() == prefix {
            exact.push(choice.clone());
        } else {
            rest.push(choice.clone());
        }
    }
    exact.extend(rest);
    exact
}

fn tokenize_tail(tail: &str, cursor: Option<usize>) -> (Vec<ArgToken<'_>>, Option<ActiveArg>) {
    let mut tokens = Vec::new();
    let mut pos = 0;
    while pos < tail.len() {
        let rest = &tail[pos..];
        let trimmed = rest.trim_start();
        if trimmed.is_empty() {
            break;
        }
        let start = tail.len() - trimmed.len();
        let len = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
        let end = start + len;
        tokens.push(ArgToken {
            text: &tail[start..end],
            range: start..end,
            has_trailing_ws: end < tail.len(),
        });
        pos = end;
    }

    let active = cursor.map(|c| {
        for (index, token) in tokens.iter().enumerate() {
            if c <= token.range.end {
                let editing_prefix = (c >= token.range.start).then(|| c - token.range.start);
                return ActiveArg {
                    index,
                    editing_prefix,
                };
            }
        }
        ActiveArg {
            index: tokens.len(),
            editing_prefix: None,
        }
    });

    (tokens, active)
}
