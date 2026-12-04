//! Console and Raw TSV presentation for mod `enable`, `disable`, and `remove`, plus structured
//! dependency impact, nested-only match tips, and confirmation summaries on stderr.

use std::{io::Write, path::Path};

use anyhow::{Context, Result, anyhow};
use mcpm_backend::operations::mods::{
    dep_graph::{CandidateState, ProblemKind, ProblemRecord},
    lifecycle::{
        NestedOnlyMatch,
        remove::{ItemRecord as RemoveItem, ItemStatus as RemoveStatus},
        set_enabled::{ItemRecord as SetEnabledItem, ItemStatus as SetEnabledStatus},
    },
};
use mcpm_lib::local::mcmod::dependency::DependencyKind;
use mcpm_rich::rich;

use crate::{
    display::{
        console::ConsoleWriter,
        dependency::format_version,
        rich::{block, line, tip},
        size::size,
        style::{OutputStyle, text, tsv},
    },
    terminal,
};

const SET_ENABLED_RAW_HEADERS: &str = "source_path\ttarget_path\tstatus\tdry_run";
const REMOVE_RAW_HEADERS: &str = "path\tfilename\tsize\tstatus";

/// Renders `mods enable` / `mods disable` results to stdout in Console or Raw TSV mode.
pub(crate) fn write_set_enabled_output(
    items: &[SetEnabledItem],
    enabled: bool,
    dry_run: bool,
    headers: bool,
    stdout: &mut impl Write,
) -> Result<()> {
    if terminal::stdout_is_tty() {
        write_set_enabled_console(items, enabled, dry_run, stdout)
    } else {
        write_set_enabled_raw(items, dry_run, headers, stdout)
    }
}

fn write_set_enabled_console(
    items: &[SetEnabledItem],
    enabled: bool,
    dry_run: bool,
    stdout: &mut impl Write,
) -> Result<()> {
    let style = OutputStyle::new();
    let mut console = ConsoleWriter::new(stdout);
    let mut changed = 0usize;
    let mut unchanged = 0usize;

    for item in items {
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

    if !items.is_empty() {
        writeln!(console)?;
    }
    let summary = match (dry_run, enabled) {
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
    stdout.flush().context("failed to flush mod lifecycle output")
}

fn write_set_enabled_raw(
    items: &[SetEnabledItem],
    dry_run: bool,
    headers: bool,
    stdout: &mut impl Write,
) -> Result<()> {
    if headers {
        writeln!(stdout, "{SET_ENABLED_RAW_HEADERS}")
            .context("failed to write mod enable/disable TSV headers")?;
    }
    for item in items {
        writeln!(
            stdout,
            "{}\t{}\t{}\t{}",
            tsv(&item.source_path.to_string_lossy()),
            tsv(&item.target_path.to_string_lossy()),
            item.status.as_str(),
            dry_run,
        )
        .context("failed to write mod enable/disable TSV row")?;
    }
    stdout
        .flush()
        .context("failed to flush mod enable/disable output")
}

/// Renders `mods remove` results to stdout in Console or Raw TSV mode.
pub(crate) fn write_remove_output(
    items: &[RemoveItem],
    dry_run: bool,
    headers: bool,
    stdout: &mut impl Write,
) -> Result<()> {
    if terminal::stdout_is_tty() {
        write_remove_console(items, dry_run, stdout)
    } else {
        write_remove_raw(items, headers, stdout)
    }
}

fn write_remove_console(
    items: &[RemoveItem],
    dry_run: bool,
    stdout: &mut impl Write,
) -> Result<()> {
    let style = OutputStyle::new();
    let mut console = ConsoleWriter::new(stdout);
    let mut total_bytes = 0u128;

    for item in items {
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

    if !items.is_empty() {
        writeln!(console)?;
    }
    let count = items.len();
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
    stdout.flush().context("failed to flush mod removal output")
}

fn write_remove_raw(
    items: &[RemoveItem],
    headers: bool,
    stdout: &mut impl Write,
) -> Result<()> {
    if headers {
        writeln!(stdout, "{REMOVE_RAW_HEADERS}")
            .context("failed to write mod removal TSV headers")?;
    }
    for item in items {
        writeln!(
            stdout,
            "{}\t{}\t{}\t{}",
            tsv(&item.path.to_string_lossy()),
            tsv(&item.filename),
            item.size,
            item.status.as_str(),
        )
        .context("failed to write mod removal TSV row")?;
    }
    stdout.flush().context("failed to flush mod removal output")
}

/// Renders detected dependency impacts to stderr (for interactive confirmation or dry-run).
pub(crate) fn write_impacts_stderr(
    impacts: &[ProblemRecord],
    heading: &str,
    stderr: &mut impl Write,
) -> Result<()> {
    let style = OutputStyle::stderr();
    let mut console = ConsoleWriter::new(stderr);
    writeln!(
        console,
        "{}",
        line(&rich!("[{heading}](warning)"), &style)
    )?;
    let mut list = console.subwriter();
    for impact in impacts {
        writeln!(list, "- {}", format_impact_line(impact, &style))?;
    }
    stderr
        .flush()
        .context("failed to flush dependency impacts")
}

/// Renders a concise warning to stderr when `-f/--force` bypassed detected dependency impacts.
pub(crate) fn write_ignored_impacts_warning(
    impacts: &[ProblemRecord],
    stderr: &mut impl Write,
) -> Result<()> {
    if impacts.is_empty() {
        return Ok(());
    }
    let count = impacts.len();
    write_impacts_stderr(
        impacts,
        &format!("Warning: ignored {count} dependency impact(s):"),
        stderr,
    )
}

/// Renders a confirmation notice to stderr before `remove --all`.
pub(crate) fn write_remove_all_warning(
    directory: &Path,
    items: &[RemoveItem],
    stderr: &mut impl Write,
) -> Result<()> {
    let style = OutputStyle::stderr();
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
    stderr
        .flush()
        .context("failed to flush remove-all warning")
}

/// Renders structured nested-only match errors and a Tip guiding `--file <OUTER_JAR>` to stderr.
pub(crate) fn write_nested_only_error(
    matches: &[NestedOnlyMatch],
    stderr: &mut impl Write,
) -> Result<()> {
    let style = OutputStyle::stderr();
    let mut console = ConsoleWriter::new(stderr);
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
    let example_file = matches
        .first()
        .and_then(|entry| entry.matches.first())
        .map(|matched| matched.outer_filename.as_str())
        .unwrap_or("<OUTER_JAR>");
    tip(
        &mut console,
        &rich!(
            "To operate on the outer archive intentionally, select it explicitly with:\n\n\
             `--file {example_file}`"
        ),
        &style,
    )?;
    stderr
        .flush()
        .context("failed to flush nested-only match diagnostic")
}

/// Builds a concise single-line error for blocked operations in Raw / non-interactive mode.
/// Detailed impact lines are rendered separately to stderr before returning this error.
pub(crate) fn blocked_error(
    action: &str,
    remove_all: bool,
    impacts: &[ProblemRecord],
) -> anyhow::Error {
    match (remove_all, impacts.len()) {
        (true, 0) => anyhow!(
            "removing all mod files requires confirmation; pass -y/--yes (or -f/--force) in Raw or non-interactive mode"
        ),
        (true, count) => anyhow!(
            "refusing to {action} all mods in non-interactive mode ({count} dependency impact(s)); pass -f/--force to confirm and proceed"
        ),
        (false, count) => anyhow!(
            "refusing to {action} mods in non-interactive mode due to {count} dependency impact(s); pass -f/--force to proceed anyway or update related mods together"
        ),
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
