//! Session-local attach command suggestion engine, host dialect contract, and command catalog;
//! contains zero `ratatui` dependencies.

use kacco::operations::shim::{NodeStage, RuntimeState, ServerStage};
use std::borrow::Cow;

// Modules

pub(super) mod cluster;
pub(super) mod head;
pub(super) mod minecraft;
pub(super) mod render;
pub(super) mod syntax;
pub(super) mod velocity;

// Re-exports

pub(crate) use head::MAX_INPUT_BYTES;
pub(crate) use minecraft::help_page_count;
pub(super) use syntax::{Choice, Diagnostic, DiagnosticKind, Syntax, TailInput};

/// Live lifecycle readiness of the focused shim, distinguishing active auto-restart countdowns
/// from terminal `Exited` states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RuntimeReadiness {
    pub runtime: RuntimeState,
    pub restarting: bool,
}

impl RuntimeReadiness {
    pub const fn new(runtime: RuntimeState, restarting: bool) -> Self {
        Self {
            runtime,
            restarting,
        }
    }
}

/// Whether submitting a command is currently recommended, with an explanation when it may be ineffective.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Recommendation {
    Valid,
    Invalid { reason: Cow<'static, str> },
}

/// Lifecycle readiness policy determining when a command is recommended for submission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ValidityPolicy {
    /// Always recommended regardless of runtime lifecycle stage.
    Always,
    /// Only recommended when the managed Server or Node runtime has reached `Done`.
    RequiresDone,
    /// Recommended when the runtime has reached `Done` OR while waiting in `State::Restarting`
    /// (allowing `@stop` to cancel auto-restart without a false `"has exited"` confirmation).
    RequiresDoneOrRestarting,
}

impl ValidityPolicy {
    pub(super) fn evaluate(self, readiness: RuntimeReadiness) -> Recommendation {
        match self {
            Self::Always => Recommendation::Valid,
            Self::RequiresDoneOrRestarting if readiness.restarting => Recommendation::Valid,
            Self::RequiresDone if readiness.restarting => Recommendation::Invalid {
                reason: Cow::Borrowed(match readiness.runtime {
                    RuntimeState::Server { .. } => "Server is restarting",
                    RuntimeState::Node { .. } => "Node is restarting",
                }),
            },
            Self::RequiresDone | Self::RequiresDoneOrRestarting => match readiness.runtime {
                RuntimeState::Server { stage, .. } => match stage {
                    ServerStage::Done => Recommendation::Valid,
                    ServerStage::StartingOrUnknown => Recommendation::Invalid {
                        reason: Cow::Borrowed("Server is still starting"),
                    },
                    ServerStage::GeneratingChunks(progress) => Recommendation::Invalid {
                        reason: Cow::Owned(format!(
                            "Server is generating chunks ({progress}%)"
                        )),
                    },
                    ServerStage::Stopping => Recommendation::Invalid {
                        reason: Cow::Borrowed("Server is stopping"),
                    },
                    ServerStage::Exited => Recommendation::Invalid {
                        reason: Cow::Borrowed("Server has exited"),
                    },
                },
                RuntimeState::Node { stage } => match stage {
                    NodeStage::Done => Recommendation::Valid,
                    NodeStage::Starting => Recommendation::Invalid {
                        reason: Cow::Borrowed("Node is still starting"),
                    },
                    NodeStage::Stopping => Recommendation::Invalid {
                        reason: Cow::Borrowed("Node is stopping"),
                    },
                    NodeStage::Exited => Recommendation::Invalid {
                        reason: Cow::Borrowed("Node has exited"),
                    },
                },
            },
        }
    }
}

/// Fetch lifecycle of the host console command catalog (independent of live [`RuntimeState`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CatalogState {
    /// Fixed static command catalog (e.g. Velocity).
    Static,
    /// Dynamic command catalog not yet fetched (initial state or after auto-restart reset).
    Pending,
    /// Dynamic command catalog fetched successfully.
    Ready,
    /// Dynamic catalog fetch attempt failed or produced no commands.
    Failed,
}

/// Host rule emitted when leading `/` is disallowed on console commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SlashRule {
    pub diagnostic: &'static str,
    pub command_notice: &'static str,
}

/// Host-provided explanation when the host console catalog is not currently [`CatalogState::Ready`] / [`CatalogState::Static`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CatalogNotice {
    /// Fold the suggestion panel instead of showing an unhelpful empty box.
    Fold,
    /// Show a single status message inside the panel.
    Message(EmptyMessage),
}

/// Host console dialect contract isolating Minecraft/Velocity differences from [`SuggestionEngine`].
pub(super) trait HostDialect: Send + Sync {
    fn input_heading(&self) -> &'static str;
    fn leading_ws_warning(&self) -> &'static str;
    fn disallowed_slash(&self) -> Option<SlashRule>;
    fn initial_catalog(&self) -> (CatalogState, Vec<CommandSpec>);
    fn catalog_notice(&self, state: CatalogState, runtime: RuntimeState) -> Option<CatalogNotice>;
}

/// One registered command entry in either the built-in or host console catalog.
pub(super) struct CommandSpec {
    pub name: Cow<'static, str>,
    pub display_prefix: &'static str,
    pub description: Option<&'static str>,
    pub syntax: Syntax,
    pub validity: ValidityPolicy,
    pub alias: Option<usize>,
}

/// Pure-data suggestion frame consumed by [`render`]; contains no `ratatui` types.
pub(super) struct SuggestionFrame<'a> {
    pub input_heading: &'static str,
    pub input_context: Option<&'a str>,
    pub is_builtin: bool,
    /// Ordered by `range.start`, non-overlapping, valid UTF-8 boundaries in `draft`.
    pub diagnostics: Vec<Diagnostic>,
    pub panel: Panel<'a>,
}

/// One command-list row in [`Panel::Commands`].
pub(super) struct CommandItem<'a> {
    pub display_prefix: &'static str,
    pub name: &'a str,
    pub summary: &'a str,
    pub alias_summary: Option<&'a str>,
    pub description: Option<&'static str>,
    pub recommendation: Recommendation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct EmptyMessage {
    pub text: &'static str,
    pub is_error: bool,
}

pub(super) struct CommandsPanel<'a> {
    pub items: Vec<CommandItem<'a>>,
    pub total: usize,
    pub window_start: usize,
    pub selected_in_window: Option<usize>,
    pub prefix_len: usize,
    pub notices: Vec<&'static str>,
    pub empty_message: Option<EmptyMessage>,
    pub max_items: usize,
}

pub(super) struct ArgumentsPanel<'a> {
    pub command_prefix: &'static str,
    pub command_name: &'a str,
    pub summary: &'a str,
    pub alias_summary: Option<&'a str>,
    pub description: Option<&'static str>,
    pub header_warnings: Vec<Cow<'static, str>>,
    pub items: Vec<Choice<'a>>,
    pub total: usize,
    pub window_start: usize,
    pub selected_in_window: Option<usize>,
    pub prefix_len: usize,
    pub max_items: usize,
}

pub(super) enum Panel<'a> {
    Hidden,
    Commands(CommandsPanel<'a>),
    Arguments(ArgumentsPanel<'a>),
}

/// Single-pass, cursor-aware command suggestion engine.
pub(super) struct SuggestionEngine {
    dialect: Box<dyn HostDialect>,
    input_context: Option<String>,
    builtins: Vec<CommandSpec>,
    commands: Vec<CommandSpec>,
    catalog_state: CatalogState,
    selected: Option<usize>,
}

impl SuggestionEngine {
    /// Creates an engine configured for a specific [`HostDialect`].
    pub fn new(dialect: impl HostDialect + 'static) -> Self {
        let (catalog_state, commands) = dialect.initial_catalog();
        Self {
            dialect: Box::new(dialect),
            input_context: None,
            builtins: Vec::new(),
            commands,
            catalog_state,
            selected: None,
        }
    }

    /// Hot-swaps the active [`HostDialect`] (e.g. on `@switch` between Velocity Node and Minecraft
    /// Server) while preserving session-level `@` built-in commands and input context.
    pub fn set_dialect(&mut self, dialect: impl HostDialect + 'static) {
        let (catalog_state, commands) = dialect.initial_catalog();
        self.dialect = Box::new(dialect);
        self.commands = commands;
        self.catalog_state = catalog_state;
        self.selected = None;
    }

    /// Updates the optional focus label shown in the input box title (e.g. `"Root"`, `"@lobby"`).
    pub fn set_input_context(&mut self, context: Option<String>) {
        self.input_context = context.filter(|value| !value.is_empty());
    }

    /// Registers frontend built-in `@` command specifications.
    pub fn register_builtins(&mut self, definitions: impl IntoIterator<Item = CommandSpec>) {
        self.builtins.extend(definitions);
    }

    /// Replaces the dynamic host command catalog with newly parsed commands (`None` or empty marks `Failed`).
    pub fn set_dynamic_commands(&mut self, commands: Option<Vec<CommandSpec>>) {
        if self.catalog_state == CatalogState::Static {
            return;
        }
        match commands {
            Some(list) if !list.is_empty() => {
                self.commands = list;
                self.catalog_state = CatalogState::Ready;
            }
            _ => {
                self.commands.clear();
                self.catalog_state = CatalogState::Failed;
            }
        }
        self.selected = None;
    }

    /// Resets a dynamic host catalog back to [`CatalogState::Pending`] (e.g. on server auto-restart).
    pub fn reset_dynamic_catalog(&mut self) {
        if self.catalog_state == CatalogState::Static {
            return;
        }
        self.commands.clear();
        self.catalog_state = CatalogState::Pending;
        self.selected = None;
    }

    /// Clears the highlighted selection index.
    pub fn reset_selection(&mut self) {
        self.selected = None;
    }

    /// Moves the selection cursor across the current candidate list.
    pub fn navigate(
        &mut self,
        draft: &str,
        cursor: usize,
        readiness: RuntimeReadiness,
        down: bool,
    ) {
        let analysis = self.analyze(draft, cursor, readiness);
        let count = analysis.candidate_count();
        self.selected = if count == 0 {
            None
        } else {
            Some(match self.selected.filter(|index| *index < count) {
                None => {
                    if down {
                        0
                    } else {
                        count - 1
                    }
                }
                Some(index) => {
                    if down {
                        (index + 1) % count
                    } else {
                        (index + count - 1) % count
                    }
                }
            })
        };
    }

    /// Applies the selected (or first) completion candidate's [`head::EditPlan`] atomically.
    pub fn accept(
        &mut self,
        draft: &mut String,
        cursor: usize,
        readiness: RuntimeReadiness,
    ) -> Option<usize> {
        let plan = {
            let analysis = self.analyze(draft.as_str(), cursor, readiness);
            let index = self
                .selected
                .filter(|idx| *idx < analysis.candidate_count())
                .unwrap_or(0);
            analysis.edit_plan(index)?.clone()
        };
        let new_cursor = plan.apply(draft, MAX_INPUT_BYTES)?;
        self.selected = None;
        Some(new_cursor)
    }

    /// Evaluates `(draft, cursor, readiness)` into a pure-data [`SuggestionFrame`] for rendering.
    pub fn frame<'a>(
        &'a self,
        draft: &'a str,
        cursor: usize,
        readiness: RuntimeReadiness,
    ) -> SuggestionFrame<'a> {
        let analysis = self.analyze(draft, cursor, readiness);
        let max_items = suggestions_limit();
        let panel = match analysis.panel {
            AnalyzedPanel::Hidden => Panel::Hidden,
            AnalyzedPanel::Commands {
                candidates,
                prefix_len,
                notices,
                empty_message,
            } => {
                let total = candidates.len();
                let selected = self.selected.filter(|index| *index < total);
                let window_start = selected.unwrap_or(0).saturating_sub(max_items - 1);
                let items = candidates
                    .into_iter()
                    .skip(window_start)
                    .take(max_items)
                    .map(|entry| {
                        let command = entry.command;
                        CommandItem {
                            display_prefix: command.display_prefix,
                            name: command.name.as_ref(),
                            summary: command.syntax.summary(),
                            alias_summary: self.alias_summary(command),
                            description: command.description,
                            recommendation: command.validity.evaluate(readiness),
                        }
                    })
                    .collect();
                Panel::Commands(CommandsPanel {
                    items,
                    total,
                    window_start,
                    selected_in_window: selected.map(|index| index - window_start),
                    prefix_len,
                    notices,
                    empty_message,
                    max_items,
                })
            }
            AnalyzedPanel::Arguments {
                command,
                header_warnings,
                candidates,
                prefix_len,
            } => {
                let total = candidates.len();
                let selected = self.selected.filter(|index| *index < total);
                let window_start = selected.unwrap_or(0).saturating_sub(max_items - 1);
                let items = candidates
                    .into_iter()
                    .skip(window_start)
                    .take(max_items)
                    .map(|entry| entry.choice)
                    .collect();
                Panel::Arguments(ArgumentsPanel {
                    command_prefix: command.display_prefix,
                    command_name: command.name.as_ref(),
                    summary: command.syntax.summary(),
                    alias_summary: self.alias_summary(command),
                    description: command.description,
                    header_warnings,
                    items,
                    total,
                    window_start,
                    selected_in_window: selected.map(|index| index - window_start),
                    prefix_len,
                    max_items,
                })
            }
        };

        SuggestionFrame {
            input_heading: self.dialect.input_heading(),
            input_context: self.input_context.as_deref(),
            is_builtin: analysis.is_builtin,
            diagnostics: analysis.diagnostics,
            panel,
        }
    }

    /// Single-pass analysis shared by [`Self::frame`], [`Self::navigate`], and [`Self::accept`].
    fn analyze<'a>(
        &'a self,
        draft: &'a str,
        cursor: usize,
        readiness: RuntimeReadiness,
    ) -> Analysis<'a> {
        let split = head::HeadSplit::parse(draft, cursor);
        let mut diagnostics = Vec::new();
        if let Some(ws) = split.leading_ws {
            diagnostics.push(Diagnostic::warning(ws, self.dialect.leading_ws_warning()));
        }

        let head::LineKind::Command(line) = split.kind else {
            return Analysis {
                is_builtin: false,
                diagnostics,
                panel: AnalyzedPanel::Hidden,
            };
        };

        let slash_rule = line
            .leading_slash
            .as_ref()
            .and_then(|_| self.dialect.disallowed_slash());
        let strip_slash = slash_rule
            .is_some()
            .then(|| line.leading_slash.clone())
            .flatten();
        if let (Some(range), Some(rule)) = (&line.leading_slash, slash_rule) {
            diagnostics.push(Diagnostic::danger(range.clone(), rule.diagnostic));
        }

        let catalog = if line.is_builtin {
            &self.builtins
        } else {
            &self.commands
        };

        // Check host catalog availability when not in the `@` built-in scope.
        let catalog_notice = if !line.is_builtin {
            self.dialect
                .catalog_notice(self.catalog_state, readiness.runtime)
        } else {
            None
        };

        if let Some(notice) = catalog_notice {
            sort_diagnostics(&mut diagnostics);
            return match notice {
                CatalogNotice::Fold => Analysis {
                    is_builtin: false,
                    diagnostics,
                    panel: AnalyzedPanel::Hidden,
                },
                CatalogNotice::Message(empty) => {
                    let mut notices = Vec::new();
                    if let Some(rule) = slash_rule {
                        notices.push(rule.command_notice);
                    }
                    Analysis {
                        is_builtin: false,
                        diagnostics,
                        panel: AnalyzedPanel::Commands {
                            candidates: Vec::new(),
                            prefix_len: 0,
                            notices,
                            empty_message: Some(empty),
                        },
                    }
                }
            };
        }

        // Exact command-head match: always run its TailParser for diagnostics so errors do not
        // flicker when the user moves the cursor back onto the command head.
        let matched_command = catalog.iter().find(|cmd| cmd.name.as_ref() == line.head);
        let tail_output = matched_command.map(|cmd| {
            cmd.syntax.parse(TailInput {
                tail: line.tail,
                cursor: line.tail_cursor,
            })
        });

        if let Some(output) = &tail_output {
            for diag in &output.diagnostics {
                diagnostics.push(Diagnostic {
                    range: (line.tail_offset + diag.range.start)
                        ..(line.tail_offset + diag.range.end),
                    kind: diag.kind,
                    message: diag.message.clone(),
                });
            }
        }
        sort_diagnostics(&mut diagnostics);

        // Tail mode (cursor is past command head).
        if line.tail_cursor.is_some() {
            if let (Some(command), Some(output)) = (matched_command, tail_output) {
                let mut header_warnings = Vec::new();
                if let Some(rule) = slash_rule {
                    header_warnings.push(Cow::Borrowed(rule.diagnostic));
                }
                let suppress_focus_validity = line.is_builtin
                    && command.syntax.focus_validity_only_without_args()
                    && !line.tail.trim().is_empty();
                if !suppress_focus_validity
                    && let Recommendation::Invalid { reason } = command.validity.evaluate(readiness)
                {
                    header_warnings.push(reason);
                }
                let (candidates, prefix_len) = match output.completion {
                    Some(completion) => {
                        let prefix_len = completion.prefix.len();
                        let after = &line.tail[completion.replace.end..];
                        let abs_replace = (line.tail_offset + completion.replace.start)
                            ..(line.tail_offset + completion.replace.end);
                        let list = completion
                            .candidates
                            .into_iter()
                            .map(|choice| {
                                let text = head::EditPlan::format_replacement(
                                    choice.text.as_ref(),
                                    after,
                                    choice.append_space,
                                );
                                ArgCandidate {
                                    choice,
                                    edit: head::EditPlan {
                                        strip_prefix: strip_slash.clone(),
                                        replace: abs_replace.clone(),
                                        text,
                                    },
                                }
                            })
                            .collect();
                        (list, prefix_len)
                    }
                    None => (Vec::new(), 0),
                };
                return Analysis {
                    is_builtin: line.is_builtin,
                    diagnostics,
                    panel: AnalyzedPanel::Arguments {
                        command,
                        header_warnings,
                        candidates,
                        prefix_len,
                    },
                };
            }

            // Unknown command head while cursor is in tail: show empty state, never rewrite head.
            let mut notices = Vec::new();
            if let Some(rule) = slash_rule {
                notices.push(rule.command_notice);
            }
            return Analysis {
                is_builtin: line.is_builtin,
                diagnostics,
                panel: AnalyzedPanel::Commands {
                    candidates: Vec::new(),
                    prefix_len: 0,
                    notices,
                    empty_message: None,
                },
            };
        }

        // Head mode (cursor <= head.end): match command heads against prefix before cursor.
        let prefix = line.head_prefix(split.cursor);
        let after_head = line.tail;
        let candidates = rank_commands(catalog, prefix)
            .into_iter()
            .map(|command| {
                let text = head::EditPlan::format_replacement(
                    command.name.as_ref(),
                    after_head,
                    command.syntax.space_after_head(),
                );
                CommandCandidate {
                    command,
                    edit: head::EditPlan {
                        strip_prefix: strip_slash.clone(),
                        replace: line.head_range.clone(),
                        text,
                    },
                }
            })
            .collect();

        let mut notices = Vec::new();
        if let Some(rule) = slash_rule {
            notices.push(rule.command_notice);
        }

        Analysis {
            is_builtin: line.is_builtin,
            diagnostics,
            panel: AnalyzedPanel::Commands {
                candidates,
                prefix_len: prefix.len(),
                notices,
                empty_message: None,
            },
        }
    }

    fn alias_summary<'a>(&'a self, command: &'a CommandSpec) -> Option<&'a str> {
        let mut target = command.alias?;
        for _ in 0..self.commands.len() {
            let entry = self.commands.get(target)?;
            match entry.alias {
                Some(next) => target = next,
                None => return Some(entry.syntax.summary()),
            }
        }
        None // Cyclic aliases keep their original arrow text without a derived syntax hint.
    }
}

struct Analysis<'a> {
    is_builtin: bool,
    diagnostics: Vec<Diagnostic>,
    panel: AnalyzedPanel<'a>,
}

impl Analysis<'_> {
    fn candidate_count(&self) -> usize {
        match &self.panel {
            AnalyzedPanel::Hidden => 0,
            AnalyzedPanel::Commands { candidates, .. } => candidates.len(),
            AnalyzedPanel::Arguments { candidates, .. } => candidates.len(),
        }
    }

    fn edit_plan(&self, index: usize) -> Option<&head::EditPlan> {
        match &self.panel {
            AnalyzedPanel::Hidden => None,
            AnalyzedPanel::Commands { candidates, .. } => candidates.get(index).map(|c| &c.edit),
            AnalyzedPanel::Arguments { candidates, .. } => candidates.get(index).map(|c| &c.edit),
        }
    }
}

enum AnalyzedPanel<'a> {
    Hidden,
    Commands {
        candidates: Vec<CommandCandidate<'a>>,
        prefix_len: usize,
        notices: Vec<&'static str>,
        empty_message: Option<EmptyMessage>,
    },
    Arguments {
        command: &'a CommandSpec,
        header_warnings: Vec<Cow<'static, str>>,
        candidates: Vec<ArgCandidate<'a>>,
        prefix_len: usize,
    },
}

struct CommandCandidate<'a> {
    command: &'a CommandSpec,
    edit: head::EditPlan,
}

struct ArgCandidate<'a> {
    choice: Choice<'a>,
    edit: head::EditPlan,
}

fn suggestions_limit() -> usize {
    crate::config::get().server.attach.suggestions_limit.max(1)
}

fn rank_commands<'a>(catalog: &'a [CommandSpec], prefix: &str) -> Vec<&'a CommandSpec> {
    let mut exact = Vec::new();
    let mut rest = Vec::new();
    for command in catalog {
        if !command.name.starts_with(prefix) {
            continue;
        }
        if command.name.as_ref() == prefix {
            exact.push(command);
        } else {
            rest.push(command);
        }
    }
    exact.extend(rest);
    exact
}

fn sort_diagnostics(diagnostics: &mut [Diagnostic]) {
    diagnostics.sort_by_key(|diag| (diag.range.start, diag.range.end));
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::debug;
    use crate::output::shared::managed::graph::ClusterRouteEntry;
    use kacco::operations::shim::{NodeStage, RconStatus, ServerStage};
    use std::sync::{Arc, RwLock};

    const SERVER_DONE: RuntimeReadiness = RuntimeReadiness::new(
        RuntimeState::Server {
            stage: ServerStage::Done,
            rcon: RconStatus::Connected,
        },
        false,
    );

    const NODE_DONE: RuntimeReadiness = RuntimeReadiness::new(
        RuntimeState::Node {
            stage: NodeStage::Done,
        },
        false,
    );

    fn minecraft_engine() -> SuggestionEngine {
        SuggestionEngine::new(minecraft::MinecraftDialect)
    }

    fn set_help(engine: &mut SuggestionEngine, pages: &[&str]) {
        let pages: Vec<String> = pages.iter().map(|page| (*page).to_owned()).collect();
        engine.set_dynamic_commands(Some(minecraft::parse_pages(&pages)));
    }

    fn accept_end(
        engine: &mut SuggestionEngine,
        draft: &mut String,
        readiness: RuntimeReadiness,
    ) -> Option<usize> {
        let end = draft.len();
        engine.accept(draft, end, readiness)
    }

    fn register_sample_builtins(engine: &mut SuggestionEngine) {
        engine.register_builtins([
            CommandSpec {
                name: Cow::Borrowed("@stop"),
                display_prefix: "",
                description: Some("stop"),
                syntax: Syntax::no_args(),
                validity: ValidityPolicy::RequiresDone,
                alias: None,
            },
            CommandSpec {
                name: Cow::Borrowed("@kill"),
                display_prefix: "",
                description: Some("kill"),
                syntax: Syntax::no_args(),
                validity: ValidityPolicy::Always,
                alias: None,
            },
            CommandSpec {
                name: Cow::Borrowed("@debug"),
                display_prefix: "",
                description: Some("set a frontend debug variable"),
                syntax: debug::syntax(),
                validity: ValidityPolicy::Always,
                alias: None,
            },
        ]);
    }

    #[test]
    fn cursor_aware_completion_preserves_surrounding_input_and_never_rewrites_head_from_free_tail()
    {
        let mut engine = minecraft_engine();
        set_help(
            &mut engine,
            &["/gamerule\n(keepInventory | randomTickSpeed | 規則) <value>\n/say <message>\n/sélection <cible>\n/selective [arg]"],
        );

        let mut draft = "/gamerul".to_owned();
        let mut cursor = draft.len();
        cursor = engine.accept(&mut draft, cursor, SERVER_DONE).unwrap();
        assert_eq!(draft, "/gamerule ");
        cursor = engine.accept(&mut draft, cursor, SERVER_DONE).unwrap();
        assert_eq!(draft, "/gamerule keepInventory ");
        cursor = engine.accept(&mut draft, cursor, SERVER_DONE).unwrap();
        assert_eq!(draft, "/gamerule keepInventory true");
        assert_eq!(cursor, draft.len());

        // Cursor mid-line inside argument token replaces only that token.
        let mut mid = "  /gamerule  ra  -7".to_owned();
        let cursor = engine.accept(&mut mid, 15, SERVER_DONE).unwrap();
        assert_eq!(mid, "  /gamerule  randomTickSpeed  -7");
        assert_eq!(&mid[..cursor], "  /gamerule  randomTickSpeed");

        // Unknown/mod gamerule appends space and allows arbitrary value without diagnostics.
        let mut mod_rule = "gamerule 規".to_owned();
        let cursor = accept_end(&mut engine, &mut mod_rule, SERVER_DONE).unwrap();
        assert_eq!(mod_rule, "gamerule 規則 ");
        assert!(engine.accept(&mut mod_rule, cursor, SERVER_DONE).is_none());

        // Cursor on command head mid-line completes command without touching trailing args.
        let mut head_edit = "  selecti  keep these args".to_owned();
        let cursor = engine.accept(&mut head_edit, 9, SERVER_DONE).unwrap();
        assert_eq!(head_edit, "  selective  keep these args");
        assert_eq!(&head_edit[..cursor], "  selective");

        // FreeTail command in tail mode shows Arguments header and Tab is a no-op (never yanks head).
        let mut free = "/say hello world".to_owned();
        let frame = engine.frame(&free, free.len(), SERVER_DONE);
        assert!(matches!(frame.panel, Panel::Arguments(ArgumentsPanel { total: 0, .. })));
        assert!(accept_end(&mut engine, &mut free, SERVER_DONE).is_none());
        assert_eq!(free, "/say hello world");
    }

    #[test]
    fn moving_cursor_back_to_head_keeps_tail_diagnostics_stable_without_flicker() {
        let mut engine = minecraft_engine();
        register_sample_builtins(&mut engine);

        // Completed invalid second arg stays red even when cursor moves back into `@debug`.
        let invalid = "@debug display_content_range nope";
        let frame_head = engine.frame(invalid, 4, SERVER_DONE);
        assert!(matches!(frame_head.panel, Panel::Commands(_)));
        assert_eq!(frame_head.diagnostics.len(), 1);
        assert_eq!(&invalid[frame_head.diagnostics[0].range.clone()], "nope");

        // In-progress valid prefix at EOL stays diagnostic-free even when cursor moves back to head.
        let in_progress = "@debug display_";
        assert!(
            engine
                .frame(in_progress, 4, SERVER_DONE)
                .diagnostics
                .is_empty()
        );
        // Trailing space finishes the incomplete prefix -> diagnosed immediately.
        let finished = "@debug display_ ";
        assert_eq!(
            engine.frame(finished, finished.len(), SERVER_DONE).diagnostics.len(),
            1
        );
    }

    #[test]
    fn builtin_no_args_flags_extra_text_and_title_omits_enter_still_sends() {
        let mut engine = minecraft_engine();
        register_sample_builtins(&mut engine);

        let mut draft = "@ki".to_owned();
        let cursor = accept_end(&mut engine, &mut draft, SERVER_DONE).unwrap();
        assert_eq!(draft, "@kill");
        assert_eq!(cursor, 5);

        let bad_stop = "@stop now";
        let frame = engine.frame(bad_stop, bad_stop.len(), SERVER_DONE);
        assert_eq!(frame.diagnostics.len(), 1);
        assert_eq!(&bad_stop[frame.diagnostics[0].range.clone()], "now");
        let rendered = render::input(bad_stop, &frame, None, "Alt");
        assert!(!rendered.title.to_string().contains("Enter still sends"));
    }

    #[test]
    fn minecraft_catalog_status_respects_rcon_lifecycle_and_restart_reset() {
        let mut engine = minecraft_engine();
        register_sample_builtins(&mut engine);

        let unavailable = RuntimeReadiness::new(
            RuntimeState::Server {
                stage: ServerStage::Done,
                rcon: RconStatus::Unavailable,
            },
            false,
        );
        assert!(matches!(
            engine.frame("list", 4, unavailable).panel,
            Panel::Hidden
        ));
        // `@@stop` is an escaped host literal, not a built-in, so it folds when RCON is unavailable.
        assert!(matches!(
            engine.frame("@@stop", 6, unavailable).panel,
            Panel::Hidden
        ));
        // `@` built-ins remain available even when RCON is unavailable.
        assert!(matches!(
            engine.frame("@", 1, unavailable).panel,
            Panel::Commands(CommandsPanel { total: 3, .. })
        ));

        let waiting = RuntimeReadiness::new(
            RuntimeState::Server {
                stage: ServerStage::StartingOrUnknown,
                rcon: RconStatus::Unknown,
            },
            false,
        );
        assert!(matches!(
            engine.frame("list", 4, waiting).panel,
            Panel::Commands(CommandsPanel {
                empty_message: Some(EmptyMessage {
                    text: "Waiting for RCON to fetch server commands",
                    is_error: false,
                }),
                ..
            })
        ));

        let fetching = RuntimeReadiness::new(
            RuntimeState::Server {
                stage: ServerStage::Done,
                rcon: RconStatus::Connected,
            },
            false,
        );
        assert!(matches!(
            engine.frame("list", 4, fetching).panel,
            Panel::Commands(CommandsPanel {
                empty_message: Some(EmptyMessage {
                    text: "Fetching server commands via RCON...",
                    is_error: false,
                }),
                ..
            })
        ));

        // Stopping/Exited before catalog ever loaded folds instead of falsely waiting for RCON.
        let exited = RuntimeReadiness::new(
            RuntimeState::Server {
                stage: ServerStage::Exited,
                rcon: RconStatus::Unknown,
            },
            false,
        );
        assert!(matches!(
            engine.frame("list", 4, exited).panel,
            Panel::Hidden
        ));

        // Failed fetch shows error; auto-restart reset clears back to Pending.
        engine.set_dynamic_commands(None);
        assert!(matches!(
            engine.frame("list", 4, fetching).panel,
            Panel::Commands(CommandsPanel {
                empty_message: Some(EmptyMessage {
                    text: "Failed to fetch server help",
                    is_error: true,
                }),
                ..
            })
        ));
        engine.reset_dynamic_catalog();
        assert!(matches!(
            engine.frame("list", 4, waiting).panel,
            Panel::Commands(CommandsPanel {
                empty_message: Some(EmptyMessage {
                    text: "Waiting for RCON to fetch server commands",
                    is_error: false,
                }),
                ..
            })
        ));
    }

    #[test]
    fn velocity_multi_diagnostic_and_head_before_tail_tab_completion() {
        let mut engine = SuggestionEngine::new(velocity::VelocityDialect);

        // Pure leading spaces keep panel hidden while preserving leading-space warning diagnostic.
        let spaces = engine.frame("   ", 3, NODE_DONE);
        assert!(matches!(spaces.panel, Panel::Hidden));
        assert_eq!(spaces.diagnostics.len(), 1);
        assert_eq!(spaces.diagnostics[0].kind, DiagnosticKind::Warning);
        assert_eq!(spaces.diagnostics[0].range, 0..3);

        // Leading spaces + Velocity `/` coexist cleanly in sorted non-overlapping order.
        let both = "  /velocity";
        let frame = engine.frame(both, both.len(), NODE_DONE);
        assert_eq!(frame.diagnostics.len(), 2);
        assert_eq!(frame.diagnostics[0].range, 0..2);
        assert_eq!(frame.diagnostics[0].kind, DiagnosticKind::Warning);
        assert_eq!(frame.diagnostics[1].range, 2..3);
        assert_eq!(frame.diagnostics[1].kind, DiagnosticKind::Danger);
        let rendered = render::input(both, &frame, None, "Alt");
        assert!(rendered.title.to_string().contains("Enter still sends"));
        assert!(rendered.title.to_string().contains("Leading spaces"));

        // Exact command head without trailing space stays in head mode: Tab strips `/` + adds space.
        let mut bare = "/velocity".to_owned();
        let cursor = accept_end(&mut engine, &mut bare, NODE_DONE).unwrap();
        assert_eq!(bare, "velocity ");
        assert_eq!(cursor, bare.len());
        // Next Tab enters tail and fills first subcommand.
        let cursor = engine.accept(&mut bare, cursor, NODE_DONE).unwrap();
        assert_eq!(bare, "velocity plugins");
        assert_eq!(cursor, bare.len());

        // Bare "/" strips `/` and inserts first Velocity command.
        let mut slash = "/".to_owned();
        let cursor = accept_end(&mut engine, &mut slash, NODE_DONE).unwrap();
        assert_eq!(slash, "velocity ");
        assert_eq!(cursor, slash.len());

        // Mid-line argument completion strips `/` and preserves trailing args.
        let mut arg_draft = "  /velocity  p  extra".to_owned();
        let cursor = engine.accept(&mut arg_draft, 14, NODE_DONE).unwrap();
        assert_eq!(arg_draft, "  velocity  plugins  extra");
        assert_eq!(&arg_draft[..cursor], "  velocity  plugins");
    }

    #[test]
    fn help_parser_splits_glued_entries_resolves_aliases_and_extracts_generic_enums() {
        let mut engine = minecraft_engine();
        set_help(
            &mut engine,
            &[concat!(
                "/advancement (grant|revoke)",
                "/custom <player/uuid> [on/off] {a/b} ★ (<unclosed/path)",
                "/gamerule (keepInventory|randomTickSpeed)",
                "/experience (add|set|query)",
                "/xp -> experience",
                "//wand",
                "//set <pattern>",
                "/stop",
            )],
        );
        let entries: Vec<(&str, &str)> = engine
            .commands
            .iter()
            .map(|cmd| (cmd.name.as_ref(), cmd.syntax.summary()))
            .collect();
        assert_eq!(
            entries,
            vec![
                ("advancement", "(grant|revoke)"),
                ("custom", "<player/uuid> [on/off] {a/b} ★ (<unclosed/path)"),
                ("gamerule", "<type> <value>"),
                ("experience", "(add|set|query)"),
                ("xp", "-> experience"),
                ("/wand", ""),
                ("/set", "<pattern>"),
                ("stop", ""),
            ]
        );
        assert_eq!(
            engine.alias_summary(&engine.commands[4]),
            Some("(add|set|query)")
        );

        // Phase 2 generic enum completes `/advancement g` without flagging custom/extra args.
        let mut adv = "/advancement g".to_owned();
        let cursor = accept_end(&mut engine, &mut adv, SERVER_DONE).unwrap();
        assert_eq!(adv, "/advancement grant");
        assert_eq!(cursor, adv.len());
        assert!(
            engine
                .frame("/advancement custom_sub arg1 arg2", 33, SERVER_DONE)
                .diagnostics
                .is_empty()
        );

        // WorldEdit double-slash head completion preserves both slashes.
        let mut we = "//wa".to_owned();
        let cursor = accept_end(&mut engine, &mut we, SERVER_DONE).unwrap();
        assert_eq!(we, "//wand ");
        assert_eq!(cursor, we.len());
    }

    #[test]
    fn help_parser_handles_paginated_headers_tips_or_usages_and_alias_cycles() {
        let page1 = concat!(
            "--- Showing help page 1 of 10 (/help <page>) ---",
            "/effect <player> <effect> [seconds] [amplifier] [hideParticles] OR /effect <player> clear",
            "/clone <x1> <y1> <z1> <x2> <y2> <z2> <x> <y> <z> [maskMode] [cloneMode]",
            "Tip: Use the <tab> key while typing a command to auto-complete the command or its arguments",
        );
        let page2 = concat!(
            "--- Showing help page 2 of 10 (/help <page>) ---",
            "/list",
            "/spawnpoint OR /spawnpoint <player> OR /spawnpoint <player> <x> <y> <z>",
            "/list",
            "/a -> b\n/b -> a",
        );
        assert_eq!(help_page_count(page1), Some(10));
        assert_eq!(
            help_page_count("--------- Help: Index (1/120) ---------------------------\n/stop"),
            Some(120)
        );
        assert_eq!(help_page_count("/advancement (grant|revoke)/stop"), None);

        let mut engine = minecraft_engine();
        set_help(&mut engine, &[page1, page2]);
        assert_eq!(engine.alias_summary(&engine.commands[4]), None);
        assert_eq!(
            engine.commands[0].syntax.summary(),
            "<player> <effect> [seconds] [amplifier] [hideParticles] OR /effect <player> clear"
        );
        assert_eq!(
            engine.commands[3].syntax.summary(),
            "OR /spawnpoint <player> OR /spawnpoint <player> <x> <y> <z>"
        );
    }

    #[test]
    fn dialect_hot_swap_preserves_builtins_resets_catalog_and_updates_input_context() {
        let mut engine = SuggestionEngine::new(velocity::VelocityDialect);
        register_sample_builtins(&mut engine);
        engine.set_input_context(Some("Root".to_owned()));

        let vel_frame = engine.frame("vel", 3, NODE_DONE);
        assert_eq!(vel_frame.input_heading, "Velocity Command Input");
        assert_eq!(vel_frame.input_context, Some("Root"));
        assert!(matches!(
            vel_frame.panel,
            Panel::Commands(CommandsPanel { total: 1, .. })
        ));
        let vel_title = render::input("vel", &vel_frame, None, "Alt")
            .title
            .to_string();
        assert!(vel_title.contains("Velocity Command Input · Root"));

        // Switch focus to a Minecraft child server: builtins survive, Velocity static commands reset.
        engine.set_dialect(minecraft::MinecraftDialect);
        engine.set_input_context(Some("@lobby".to_owned()));
        assert!(matches!(
            engine.frame("@", 1, SERVER_DONE).panel,
            Panel::Commands(CommandsPanel { total: 3, .. })
        ));
        assert!(matches!(
            engine.frame("vel", 3, SERVER_DONE).panel,
            Panel::Commands(CommandsPanel {
                empty_message: Some(EmptyMessage {
                    text: "Fetching server commands via RCON...",
                    is_error: false,
                }),
                ..
            })
        ));
        let mc_frame = engine.frame("say hi", 6, SERVER_DONE);
        let mc_title = render::input("say hi", &mc_frame, None, "Alt")
            .title
            .to_string();
        assert!(mc_title.contains("Command Input · @lobby"));

        // Switch back to Velocity Node: static Velocity catalog is immediately active, builtins intact.
        engine.set_dialect(velocity::VelocityDialect);
        engine.set_input_context(Some("Root".to_owned()));
        assert!(matches!(
            engine.frame("@", 1, NODE_DONE).panel,
            Panel::Commands(CommandsPanel { total: 3, .. })
        ));
        assert!(matches!(
            engine.frame("vel", 3, NODE_DONE).panel,
            Panel::Commands(CommandsPanel { total: 1, .. })
        ));
    }

    #[test]
    fn cluster_routes_grammar_completes_dynamically_and_suppresses_focus_warning_with_arg() {
        let routes = Arc::new(RwLock::new(vec![
            ClusterRouteEntry {
                route: "lobby".to_owned(),
                description: "[Paper] Running · Done".to_owned(),
                active: true,
            },
            ClusterRouteEntry {
                route: "minigames/bed".to_owned(),
                description: "[Purpur] Exited".to_owned(),
                active: false,
            },
        ]));
        let mut engine = SuggestionEngine::new(velocity::VelocityDialect);
        engine.register_builtins([
            CommandSpec {
                name: Cow::Borrowed("@stop"),
                display_prefix: "",
                description: Some("gracefully stop current focus, root, or subserver"),
                syntax: cluster::optional_target(
                    Arc::clone(&routes),
                    cluster::RoutePreference::ActiveFirst,
                ),
                validity: ValidityPolicy::RequiresDoneOrRestarting,
                alias: None,
            },
            CommandSpec {
                name: Cow::Borrowed("@launch"),
                display_prefix: "",
                description: Some("launch root or a cluster subserver"),
                syntax: cluster::required_target(
                    Arc::clone(&routes),
                    cluster::RoutePreference::InactiveFirst,
                ),
                validity: ValidityPolicy::Always,
                alias: None,
            },
        ]);

        // OptionalTarget does NOT append space on head completion; RequiredTarget DOES.
        let mut stop_head = "@st".to_owned();
        let cursor = accept_end(&mut engine, &mut stop_head, NODE_DONE).unwrap();
        assert_eq!(stop_head, "@stop");
        assert_eq!(cursor, 5);

        let mut launch_head = "@la".to_owned();
        let cursor = accept_end(&mut engine, &mut launch_head, NODE_DONE).unwrap();
        assert_eq!(launch_head, "@launch ");
        assert_eq!(cursor, 8);

        // Route completion uses live descriptions and does not append trailing space.
        let mut draft = "@launch mi".to_owned();
        let cursor = accept_end(&mut engine, &mut draft, NODE_DONE).unwrap();
        assert_eq!(draft, "@launch minigames/bed");
        assert_eq!(cursor, draft.len());

        // Non-strict slot 0 accepts unknown route names without diagnostics; slot 1 is forbidden.
        assert!(
            engine
                .frame("@launch custom_route", 20, NODE_DONE)
                .diagnostics
                .is_empty()
        );
        let extra = "@launch lobby extra";
        let extra_frame = engine.frame(extra, extra.len(), NODE_DONE);
        assert_eq!(extra_frame.diagnostics.len(), 1);
        assert_eq!(&extra[extra_frame.diagnostics[0].range.clone()], "extra");

        // Live route snapshot updates are picked up immediately without re-registering builtins.
        routes.write().unwrap().push(ClusterRouteEntry {
            route: "skyblock".to_owned(),
            description: "[Paper] No managed run".to_owned(),
            active: false,
        });
        let mut updated = "@stop sky".to_owned();
        accept_end(&mut engine, &mut updated, NODE_DONE).unwrap();
        assert_eq!(updated, "@stop skyblock");

        // While focus is Starting: `@stop ` warns about current focus, but `@stop lobby` suppresses
        // the focus warning because it targets another subserver.
        let starting = RuntimeReadiness::new(
            RuntimeState::Node {
                stage: NodeStage::Starting,
            },
            false,
        );
        let no_arg_frame = engine.frame("@stop ", 6, starting);
        let Panel::Arguments(args_no_arg) = no_arg_frame.panel else {
            panic!("expected Arguments panel");
        };
        assert_eq!(args_no_arg.header_warnings.len(), 1);

        let with_arg_frame = engine.frame("@stop lobby", 11, starting);
        let Panel::Arguments(args_with_arg) = with_arg_frame.panel else {
            panic!("expected Arguments panel");
        };
        assert!(args_with_arg.header_warnings.is_empty());

        // During State::Restarting: RequiresDoneOrRestarting is valid (no bogus "has exited" prompt).
        let restarting = RuntimeReadiness::new(
            RuntimeState::Server {
                stage: ServerStage::Exited,
                rcon: RconStatus::Unknown,
            },
            true,
        );
        assert_eq!(
            ValidityPolicy::RequiresDoneOrRestarting.evaluate(restarting),
            Recommendation::Valid
        );
        assert!(matches!(
            ValidityPolicy::RequiresDone.evaluate(restarting),
            Recommendation::Invalid { reason } if reason == "Server is restarting"
        ));
    }
}
