//! Unified output contract for `mods remove` (`rm`) (`Console` and `JSON`).

use std::{
    io::{self, Write},
    path::Path,
};

use kacco::operations::mods::{
    dep_graph::ProblemRecord,
    lifecycle::{
        NestedOnlyMatch,
        remove::{ItemRecord as RemoveItem, ItemStatus as RemoveStatus},
    },
};
use kacco_rich::rich;

use crate::{
    display::{
        console::ConsoleWriter,
        rich::line,
        size::size,
        style::text,
    },
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

use super::enable::{Outcome, stderr_style};

/// Supported output modes for `mods remove` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mods remove` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) outcome: Outcome,
    pub(crate) directory: Option<&'a Path>,
    pub(crate) requires_confirm_all: bool,
    pub(crate) items: &'a [RemoveItem],
    pub(crate) impacts: &'a [ProblemRecord],
    pub(crate) ignored_impacts: &'a [ProblemRecord],
    pub(crate) nested_only_matches: &'a [NestedOnlyMatch],
}

/// Stable JSON wire specifications for `mods remove --json`.
pub(crate) mod json {
    use crate::output::{
        json::JsonOutput,
        shared::mods::{enable, meta},
    };

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mods remove --json`.
        pub(crate) struct Remove {
            action: #[serde(rename_all = "snake_case")] enum {
                Remove,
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
            requires_confirm_all: bool,
            items: [Item {
                path: String,
                filename: String,
                size: u64,
                enabled: bool,
                status: #[serde(rename_all = "snake_case")] enum {
                    Removed,
                    WouldRemove,
                },
            }],
            impacts: [meta::json::Problem],
            ignored_impacts: [meta::json::Problem],
            nested_only_matches: [enable::json::NestedOnlyMatch],
        }
    }

    impl JsonOutput for Remove {}
}

impl ToJson for Output<'_> {
    type Spec = json::Remove;

    fn to_json(&self) -> Self::Spec {
        use json::remove::{Action, Item, Outcome as JsonOutcome, item::Status};

        json::Remove {
            action: Action::Remove,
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
            requires_confirm_all: self.requires_confirm_all,
            items: self
                .items
                .iter()
                .map(|item| Item {
                    path: item.path.to_string_lossy().into_owned(),
                    filename: item.filename.clone(),
                    size: item.size,
                    enabled: item.enabled,
                    status: match item.status {
                        RemoveStatus::Removed => Status::Removed,
                        RemoveStatus::WouldRemove => Status::WouldRemove,
                    },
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
        let mut total_bytes = 0u128;

        for item in self.items {
            total_bytes += u128::from(item.size);
            let verb = match item.status {
                RemoveStatus::Removed => style.success("Removed"),
                RemoveStatus::WouldRemove => style.warning("Would remove"),
            };
            let state = if item.enabled {
                style.muted("enabled")
            } else {
                style.muted("disabled")
            };
            writeln!(
                console,
                "{} {} ({}, {})",
                verb,
                style.primary(text(&item.filename)),
                size(u128::from(item.size), &style),
                state,
            )?;
        }

        if !self.items.is_empty() {
            writeln!(console)?;
        }
        let count = self.items.len();
        let total_formatted = size(total_bytes, &style);
        if dry_run {
            writeln!(
                console,
                "{} would remove {} mod file(s) ({}).",
                style.warning("Dry run:"),
                style.secondary(count.to_string()),
                total_formatted,
            )?;
        } else if count == 0 {
            writeln!(
                console,
                "{}",
                line(&rich!("[No mod files to remove.](muted)"), &style)
            )?;
        } else {
            writeln!(
                console,
                "{} ({})",
                style.success(format!("Removed {count} mod file(s).")),
                total_formatted,
            )?;
        }
        out.flush()
    }
}

/// Renders a confirmation notice to stderr before `remove --all`.
pub(crate) fn write_remove_all_warning(
    directory: &Path,
    items: &[RemoveItem],
    mode: ConsoleMode,
    stderr: &mut impl Write,
) -> io::Result<()> {
    let style = stderr_style(mode);
    let mut console = ConsoleWriter::new(stderr);
    let count = items.len();
    let total_bytes: u128 = items.iter().map(|item| u128::from(item.size)).sum();
    let dir_display = directory.to_string_lossy();
    let total_str = size(total_bytes, &style);
    writeln!(
        console,
        "{} ({}, {})",
        line(
            &rich!(
                "[You are about to remove all {count} mod file(s) from](warning) `{dir_display}`"
            ),
            &style
        ),
        total_str,
        style.muted("cache entries are not affected"),
    )?;
    stderr.flush()
}
