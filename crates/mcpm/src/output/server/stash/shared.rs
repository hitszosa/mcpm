//! Shared frontend-owned output schemas, Console rendering helpers, and progress tracking for `mcpm stash`.

use std::io::{self, Write};

use kacco::operations::server::stash::{Selector, StashSnapshot};

use crate::{
    diagnostics,
    display::{
        console::ConsoleWriter,
        error as display_error, rich,
        size::size,
        style::{OutputStyle, text},
    },
    output::{ConsoleMode, ToJson, shared::backup_verification},
};

pub(crate) use crate::output::shared::file_progress::FileProgress;

/// Stable JSON wire specifications shared across `mcpm stash` subcommands.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, shared::error};

    kacco_json::json! {
        #![derive(Debug, Clone)]
        #![json(serialize_only)]

        /// Snapshot identity metadata shared by `create`, `rename`, `switch`, `list`, `info`, and `status`.
        pub(crate) struct StashSnapshot {
            id: String,
            name: String,
            created_at: String,
            backup_id: String,
        }

        /// Shared per-target JSON item for `stash delete` and `stash verify` Arrays.
        pub(crate) struct BatchItem {
            target: String,
            target_type: #[serde(rename_all = "snake_case")] enum {
                Name,
                Id,
                Head,
            },
            status: #[serde(rename_all = "snake_case")] enum {
                Deleted,
                Valid,
                Failed,
            },
            id: Option<String>,
            name: Option<String>,
            created_at: Option<String>,
            backup_id: Option<String>,
            error: Option<error::json::Error>,
        }
    }

    impl JsonOutput for StashSnapshot {}
    impl JsonOutput for BatchItem {}
}

impl ToJson for StashSnapshot {
    type Spec = json::StashSnapshot;

    fn to_json(&self) -> Self::Spec {
        json::StashSnapshot {
            id: self.id.to_string(),
            name: self.name.clone(),
            created_at: self.created_at.clone(),
            backup_id: self.backup_id.to_string(),
        }
    }
}

impl json::BatchItem {
    /// Builds a succeeded batch item (`deleted` or `valid`) from a resolved snapshot.
    pub(crate) fn ok(
        selector: &Selector,
        status: json::batch_item::Status,
        stash: &StashSnapshot,
    ) -> Self {
        Self {
            target: selector_label(selector),
            target_type: selector_target_type(selector),
            status,
            id: Some(stash.id.to_string()),
            name: Some(stash.name.clone()),
            created_at: Some(stash.created_at.clone()),
            backup_id: Some(stash.backup_id.to_string()),
            error: None,
        }
    }

    /// Builds a failed batch item with an embedded full diagnostic JSON node.
    pub(crate) fn failed(selector: &Selector, error: &anyhow::Error) -> Self {
        Self {
            target: selector_label(selector),
            target_type: selector_target_type(selector),
            status: json::batch_item::Status::Failed,
            id: None,
            name: None,
            created_at: None,
            backup_id: None,
            error: Some(diagnostics::to_error_json(error)),
        }
    }

    /// Builds the leading synthetic `HEAD` failure entry for `stash verify --json`.
    pub(crate) fn head_failed(error: &anyhow::Error) -> Self {
        Self {
            target: "HEAD".to_owned(),
            target_type: json::batch_item::TargetType::Head,
            status: json::batch_item::Status::Failed,
            id: None,
            name: None,
            created_at: None,
            backup_id: None,
            error: Some(diagnostics::to_error_json(error)),
        }
    }
}

/// Returns the user-facing selector label (`name` or UUID string).
pub(crate) fn selector_label(selector: &Selector) -> String {
    match selector {
        Selector::Name(name) => name.clone(),
        Selector::Id(id) => id.to_string(),
    }
}

/// Returns the canonical wire target type string (`"name"` or `"id"`).
pub(crate) fn selector_type_str(selector: &Selector) -> &'static str {
    match selector {
        Selector::Name(_) => "name",
        Selector::Id(_) => "id",
    }
}

/// Maps a [`Selector`] to its JSON batch `target_type` enum variant.
pub(crate) fn selector_target_type(selector: &Selector) -> json::batch_item::TargetType {
    match selector {
        Selector::Name(_) => json::batch_item::TargetType::Name,
        Selector::Id(_) => json::batch_item::TargetType::Id,
    }
}

/// Formats byte sizes with binary units in `Interactive` mode and exact byte counts in `Plain`.
pub(crate) fn format_size(bytes: u128, mode: ConsoleMode, style: &OutputStyle) -> String {
    match mode {
        ConsoleMode::Interactive => size(bytes, style),
        ConsoleMode::Plain => format!("{bytes} bytes"),
    }
}

/// Renders single-snapshot write operations (`create`, `switch`, `rename`) for Console mode.
pub(crate) fn write_single_operation_console(
    out: &mut impl Write,
    mode: ConsoleMode,
    operation: &str,
    stash: &StashSnapshot,
    status: &str,
) -> io::Result<()> {
    let style = mode.style();
    let mut console = ConsoleWriter::new(out);
    writeln!(
        console,
        "{operation}: {}  {}",
        style.primary(text(&stash.name)),
        style.success(status),
    )?;
    let mut details = console.subwriter();
    match mode {
        ConsoleMode::Interactive => {
            writeln!(details, "{}", style.muted(stash.id))?;
        }
        ConsoleMode::Plain => {
            writeln!(details, "ID: {}", stash.id)?;
            writeln!(details, "Created: {}", text(&stash.created_at))?;
            writeln!(details, "Backup: {}", stash.backup_id)?;
        }
    }
    Ok(())
}

/// Renders one per-target batch item (`delete` or `verify`) directly to `stdout`.
pub(crate) fn write_batch_item_console(
    out: &mut impl Write,
    mode: ConsoleMode,
    operation: &str,
    ok_status: &str,
    selector: &Selector,
    outcome: &Result<StashSnapshot, anyhow::Error>,
) -> io::Result<()> {
    let style = mode.style();
    let mut console = ConsoleWriter::new(out);
    match outcome {
        Ok(stash) => {
            writeln!(
                console,
                "{operation}: {}  {}",
                style.primary(text(&stash.name)),
                style.success(ok_status),
            )?;
            let mut details = console.subwriter();
            match mode {
                ConsoleMode::Interactive => {
                    writeln!(details, "{}", style.muted(stash.id))?;
                }
                ConsoleMode::Plain => {
                    writeln!(details, "ID: {}", stash.id)?;
                    writeln!(details, "Backup: {}", stash.backup_id)?;
                }
            }
        }
        Err(error) => {
            let label = selector_label(selector);
            writeln!(
                console,
                "{operation}: {}  {}",
                style.primary(text(&label)),
                style.danger("failed"),
            )?;
            let mut details = console.subwriter();
            if mode == ConsoleMode::Plain {
                writeln!(
                    details,
                    "Target: {}={}",
                    selector_type_str(selector),
                    text(&label)
                )?;
            }
            write_inline_error(&mut details, error, mode, &style)?;
        }
    }
    Ok(())
}

/// Renders a complete captured diagnostic tree and typed verification evidence inline on `stdout`.
pub(crate) fn write_inline_error(
    out: &mut ConsoleWriter<'_>,
    error: &anyhow::Error,
    mode: ConsoleMode,
    style: &OutputStyle,
) -> io::Result<()> {
    let captured = diagnostics::capture_diagnostic(error);
    display_error::write_report(out, &captured.report, captured.remote, style)?;
    backup_verification::write_verification_evidence(out, error, mode, style)?;
    for tip in &captured.tips {
        rich::tip(out, tip, style)?;
    }
    Ok(())
}
