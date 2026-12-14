//! Unified output contract for `mods enable` / `mods disable` (`Console` and `JSON`), plus
//! shared dependency-problem and nested-only-match specs reused by `mods remove`.

use std::{
    io::{self, Write},
    path::Path,
};

use anyhow::anyhow;
use kacco::operations::mods::{
    dep_graph::{CandidateState, ProblemKind, ProblemRecord},
    lifecycle::{
        NestedOnlyMatch,
        set_enabled::{ItemRecord as SetEnabledItem, ItemStatus as SetEnabledStatus},
    },
};
use kacco_lib::local::mcmod::dependency::DependencyKind;
use kacco_rich::rich;

use crate::{
    display::{
        console::ConsoleWriter,
        rich::{block, line, tip},
        style::{OutputStyle, text},
    },
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

use super::meta::format_version;

/// Supported output modes for `mods enable` / `mods disable` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Lifecycle operation outcome shared by `enable`, `disable`, and `remove`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Applied,
    DryRun,
    Blocked,
    NestedOnlyMatches,
}

/// Unified non-interactive output model for `mods enable` and `mods disable` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) enabled: bool,
    pub(crate) outcome: Outcome,
    pub(crate) directory: Option<&'a Path>,
    pub(crate) items: &'a [SetEnabledItem],
    pub(crate) impacts: &'a [ProblemRecord],
    pub(crate) ignored_impacts: &'a [ProblemRecord],
    pub(crate) nested_only_matches: &'a [NestedOnlyMatch],
}

/// Stable JSON wire specifications for `mods enable` / `mods disable` and shared lifecycle models.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, shared::mods::meta};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Structured report for a query that matched only nested sub-mods inside outer archives.
        pub(crate) struct NestedOnlyMatch {
            query: String,
            matches: [Match {
                outer_filename: String,
                nested_source: [String],
            }],
        }

        /// Top-level JSON object for `mods enable --json` and `mods disable --json`.
        pub(crate) struct SetEnabled {
            action: #[serde(rename_all = "snake_case")] enum {
                Enable,
                Disable,
            },
            outcome: #[serde(rename_all = "snake_case")] enum {
                Applied,
                DryRun,
                Blocked,
                NestedOnlyMatches,
            },
            directory: Option<String>,
            dry_run: bool,
            blocked: bool,
            items: [Item {
                source_path: String,
                target_path: String,
                source_filename: String,
                target_filename: String,
                status: #[serde(rename_all = "snake_case")] enum {
                    Enabled,
                    Disabled,
                    AlreadyEnabled,
                    AlreadyDisabled,
                },
                overwrote_existing: bool,
            }],
            impacts: [meta::json::Problem],
            ignored_impacts: [meta::json::Problem],
            nested_only_matches: [NestedOnlyMatch],
        }
    }

    impl JsonOutput for NestedOnlyMatch {}
    impl JsonOutput for SetEnabled {}
}

impl ToJson for NestedOnlyMatch {
    type Spec = json::NestedOnlyMatch;

    fn to_json(&self) -> Self::Spec {
        use json::nested_only_match::Match;

        json::NestedOnlyMatch {
            query: self.query.clone(),
            matches: self
                .matches
                .iter()
                .map(|matched| Match {
                    outer_filename: matched.outer_filename.clone(),
                    nested_source: matched.nested_source.clone(),
                })
                .collect(),
        }
    }
}

impl ToJson for Output<'_> {
    type Spec = json::SetEnabled;

    fn to_json(&self) -> Self::Spec {
        use json::set_enabled::{Action, Item, Outcome as JsonOutcome, item::Status};

        json::SetEnabled {
            action: if self.enabled {
                Action::Enable
            } else {
                Action::Disable
            },
            outcome: match self.outcome {
                Outcome::Applied => JsonOutcome::Applied,
                Outcome::DryRun => JsonOutcome::DryRun,
                Outcome::Blocked => JsonOutcome::Blocked,
                Outcome::NestedOnlyMatches => JsonOutcome::NestedOnlyMatches,
            },
            directory: self
                .directory
                .map(|path| path.to_string_lossy().into_owned()),
            dry_run: self.outcome == Outcome::DryRun,
            blocked: matches!(self.outcome, Outcome::Blocked | Outcome::NestedOnlyMatches),
            items: self
                .items
                .iter()
                .map(|item| Item {
                    source_path: item.source_path.to_string_lossy().into_owned(),
                    target_path: item.target_path.to_string_lossy().into_owned(),
                    source_filename: item.source_filename.clone(),
                    target_filename: item.target_filename.clone(),
                    status: match item.status {
                        SetEnabledStatus::Enabled => Status::Enabled,
                        SetEnabledStatus::Disabled => Status::Disabled,
                        SetEnabledStatus::AlreadyEnabled => Status::AlreadyEnabled,
                        SetEnabledStatus::AlreadyDisabled => Status::AlreadyDisabled,
                    },
                    overwrote_existing: item.overwrote_existing,
                })
                .collect(),
            impacts: self.impacts.iter().map(ToJson::to_json).collect(),
            ignored_impacts: self.ignored_impacts.iter().map(ToJson::to_json).collect(),
            nested_only_matches: self
                .nested_only_matches
                .iter()
                .map(ToJson::to_json)
                .collect(),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let dry_run = self.outcome == Outcome::DryRun;
        let mut console = ConsoleWriter::new(out);
        let mut changed = 0usize;
        let mut unchanged = 0usize;

        for item in self.items {
            let src = text(&item.source_filename);
            let dst = text(&item.target_filename);
            match item.status {
                SetEnabledStatus::Enabled => {
                    changed += 1;
                    let suffix = if item.overwrote_existing {
                        " (replaces existing file)"
                    } else {
                        ""
                    };
                    let verb = if dry_run { "Would enable" } else { "Enabled" };
                    writeln!(
                        console,
                        "{} {} {} {}{}",
                        style.success(verb),
                        style.muted(src),
                        style.muted("->"),
                        style.primary(dst),
                        style.warning(suffix),
                    )?;
                }
                SetEnabledStatus::Disabled => {
                    changed += 1;
                    let suffix = if item.overwrote_existing {
                        " (replaces existing file)"
                    } else {
                        ""
                    };
                    let verb = if dry_run {
                        "Would disable"
                    } else {
                        "Disabled"
                    };
                    writeln!(
                        console,
                        "{} {} {} {}{}",
                        style.success(verb),
                        style.muted(src),
                        style.muted("->"),
                        style.primary(dst),
                        style.warning(suffix),
                    )?;
                }
                SetEnabledStatus::AlreadyEnabled => {
                    unchanged += 1;
                    writeln!(
                        console,
                        "{} {}",
                        style.muted("Already enabled"),
                        style.secondary(src),
                    )?;
                }
                SetEnabledStatus::AlreadyDisabled => {
                    unchanged += 1;
                    writeln!(
                        console,
                        "{} {}",
                        style.muted("Already disabled"),
                        style.secondary(src),
                    )?;
                }
            }
        }

        if !self.items.is_empty() {
            writeln!(console)?;
        }
        let summary = match (dry_run, self.enabled) {
            (true, true) => rich!(
                "[Dry run:](warning) would enable [{changed}](secondary) mod(s); [{unchanged}](muted) already enabled."
            ),
            (true, false) => rich!(
                "[Dry run:](warning) would disable [{changed}](secondary) mod(s); [{unchanged}](muted) already disabled."
            ),
            (false, true) => rich!(
                "[Enabled {changed} mod(s).](success) ({unchanged} already enabled)"
            ),
            (false, false) => rich!(
                "[Disabled {changed} mod(s).](success) ({unchanged} already disabled)"
            ),
        };
        writeln!(console, "{}", line(&summary, &style))?;
        out.flush()
    }
}

/// Renders detected dependency impacts to stderr (for interactive confirmation, dry-run, or block).
pub(crate) fn write_impacts_stderr(
    impacts: &[ProblemRecord],
    heading: &str,
    mode: ConsoleMode,
    stderr: &mut impl Write,
) -> io::Result<()> {
    let style = stderr_style(mode);
    let mut console = ConsoleWriter::new(stderr);
    writeln!(console, "{}", line(&rich!("[{heading}](warning)"), &style))?;
    let mut list = console.subwriter();
    for impact in impacts {
        writeln!(list, "- {}", format_impact_line(impact, &style))?;
    }
    stderr.flush()
}

/// Renders a concise warning to stderr when `-f/--force` bypassed detected dependency impacts.
pub(crate) fn write_ignored_impacts_warning(
    impacts: &[ProblemRecord],
    mode: ConsoleMode,
    stderr: &mut impl Write,
) -> io::Result<()> {
    if impacts.is_empty() {
        return Ok(());
    }
    let count = impacts.len();
    write_impacts_stderr(
        impacts,
        &format!("Warning: ignored {count} dependency impact(s):"),
        mode,
        stderr,
    )
}

/// Renders structured nested-only match errors and a Tip guiding `--file <OUTER_JAR>` to stderr.
pub(crate) fn write_nested_only_error(
    matches: &[NestedOnlyMatch],
    mode: ConsoleMode,
    stderr: &mut impl Write,
) -> io::Result<()> {
    let style = stderr_style(mode);
    let mut console = ConsoleWriter::new(stderr);
    let example_file = matches
        .first()
        .and_then(|entry| entry.matches.first())
        .map(|matched| matched.outer_filename.as_str())
        .unwrap_or("<OUTER_JAR>");

    match mode {
        ConsoleMode::Interactive => {
            for entry in matches {
                let query = text(&entry.query);
                block(
                    &mut console,
                    &rich!(
                        "[Error:](danger) `{query}` matched only nested sub-mod(s) inside outer archive(s); refusing to modify the host archive implicitly."
                    ),
                    &style,
                )?;
                let mut sub = console.subwriter();
                for matched in &entry.matches {
                    let outer = text(&matched.outer_filename);
                    let nested_path = text(&matched.nested_source.join(" -> "));
                    writeln!(
                        sub,
                        "- {} (nested path: {})",
                        style.primary(outer),
                        style.muted(nested_path)
                    )?;
                }
            }
            tip(
                &mut console,
                &rich!(
                    "To operate on the outer archive intentionally, select it explicitly with:\n\n\
                     `--file {example_file}`"
                ),
                &style,
            )?;
        }
        ConsoleMode::Plain => {
            for entry in matches {
                let query = text(&entry.query);
                writeln!(
                    console,
                    "Error: `{query}` matched only nested sub-mod(s) inside outer archive(s); refusing to modify the host archive implicitly."
                )?;
                let mut sub = console.subwriter();
                for matched in &entry.matches {
                    let outer = text(&matched.outer_filename);
                    let nested_path = text(&matched.nested_source.join(" -> "));
                    writeln!(sub, "- {outer} (nested path: {nested_path})")?;
                }
            }
            writeln!(
                console,
                "tip: To operate on the outer archive intentionally, select it explicitly with `--file {}`.",
                text(example_file)
            )?;
        }
    }
    stderr.flush()
}

/// Builds a concise single-line error for blocked operations in non-interactive Console mode.
pub(crate) fn blocked_error(
    action: &str,
    remove_all: bool,
    impacts: &[ProblemRecord],
) -> anyhow::Error {
    match (remove_all, impacts.len()) {
        (true, 0) => anyhow!(
            "removing all mod files requires confirmation; pass -y/--yes (or -f/--force) in non-interactive mode"
        ),
        (true, count) => anyhow!(
            "refusing to {action} all mods in non-interactive mode ({count} dependency impact(s)); pass -f/--force to confirm and proceed"
        ),
        (false, count) => anyhow!(
            "refusing to {action} mods in non-interactive mode due to {count} dependency impact(s); pass -f/--force to proceed anyway or update related mods together"
        ),
    }
}

pub(super) fn stderr_style(mode: ConsoleMode) -> OutputStyle {
    match mode {
        ConsoleMode::Interactive => OutputStyle::stderr(),
        ConsoleMode::Plain => OutputStyle::plain(),
    }
}

fn format_impact_line(impact: &ProblemRecord, style: &OutputStyle) -> String {
    let target = format!("{}:{}", text(&impact.loader), text(&impact.modid));
    let version = impact
        .version_requirement
        .as_ref()
        .map(|constraint| format!(" ({})", text(&format_version(constraint))))
        .unwrap_or_default();
    match impact.kind {
        ProblemKind::MissingDependency => {
            let by = text(impact.declared_by.as_deref().unwrap_or("?"));
            format!(
                "{} requires {}{} — {}",
                style.primary(by),
                style.secondary(target),
                style.muted(version),
                style.danger("missing"),
            )
        }
        ProblemKind::IncompatibleVersion => {
            let by = text(impact.declared_by.as_deref().unwrap_or("?"));
            format!(
                "{} requires {}{} — {}",
                style.primary(by),
                style.secondary(target),
                style.muted(version),
                style.danger("incompatible version"),
            )
        }
        ProblemKind::UnverifiedDependency => {
            let by = text(impact.declared_by.as_deref().unwrap_or("?"));
            format!(
                "{} requires {}{} — {}",
                style.primary(by),
                style.secondary(target),
                style.muted(version),
                style.warning("version could not be verified"),
            )
        }
        ProblemKind::ConflictDetected => {
            let by = text(impact.declared_by.as_deref().unwrap_or("?"));
            let relation = match impact.relation_kind {
                Some(DependencyKind::Breaks) => "breaks",
                _ => "conflicts with",
            };
            format!(
                "{} {} {}{}",
                style.primary(by),
                style.danger(relation),
                style.secondary(target),
                style.muted(version),
            )
        }
        ProblemKind::UnverifiedConflict => {
            let by = text(impact.declared_by.as_deref().unwrap_or("?"));
            format!(
                "{} {} {}{}",
                style.primary(by),
                style.warning("may conflict with"),
                style.secondary(target),
                style.muted(version),
            )
        }
        ProblemKind::DuplicatePrimary => {
            let count = match impact.candidate_state {
                CandidateState::PrimaryDuplicates { count } => count,
                _ => 2,
            };
            format!(
                "{} {} ({} enabled files)",
                style.danger("duplicate top-level mod"),
                style.secondary(target),
                count,
            )
        }
    }
}
