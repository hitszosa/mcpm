//! Console problem-tree / status presentation and Raw 7-column TSV formatting for `mods check`.

use std::io::Write;

use anyhow::{Context, Result};
use mcpm_backend::operations::mods::dep_graph::{
    BuildOutput, CandidateState, ProblemKind, ProblemRecord,
};
use mcpm_lib::local::mcmod::dependency::DependencyKind;
use mcpm_rich::rich;

use crate::{
    display::{
        dependency::format_version,
        rich::line,
        style::{OutputStyle, tsv},
    },
    terminal,
};

use super::tree;

const RAW_HEADERS: &str =
    "issue_kind\tloader\tmodid\tdeclared_by\trelation_kind\tversion_req\tcandidate_state";

/// Renders `mods check` output to stdout according to the active Console or Raw mode.
pub(crate) fn write_output(
    graph: &BuildOutput,
    allow_incomplete: bool,
    headers: bool,
    stdout: &mut impl Write,
) -> Result<()> {
    if terminal::stdout_is_tty() {
        write_console(graph, allow_incomplete, stdout)
    } else {
        write_raw(&graph.issues, headers, stdout)
    }
}

/// Writes the Console problem tree or status message.
pub(crate) fn write_console(
    graph: &BuildOutput,
    allow_incomplete: bool,
    stdout: &mut impl Write,
) -> Result<()> {
    if tree::write_graph(&graph.problems, stdout)? == 0 {
        let style = OutputStyle::new();
        let message = if graph.identification_failures == 0 {
            rich!("[Check passed. No problems found.](success)")
        } else if allow_incomplete {
            rich!(
                "[Check passed with warnings. Some mod files could not be identified.](warning)"
            )
        } else {
            rich!("[Check incomplete. Some mod files could not be identified.](warning)")
        };
        writeln!(stdout, "{}", line(&message, &style))
            .context("failed to write dependency check result")?;
    }
    stdout
        .flush()
        .context("failed to flush dependency check output")
}

/// Writes structured problems as 7-column Raw TSV; produces no prose when empty.
pub(crate) fn write_raw(
    issues: &[ProblemRecord],
    headers: bool,
    stdout: &mut impl Write,
) -> Result<()> {
    if headers {
        writeln!(stdout, "{RAW_HEADERS}")
            .context("failed to write dependency check TSV headers")?;
    }
    for issue in issues {
        writeln!(
            stdout,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            issue_kind(issue.kind),
            tsv(&issue.loader),
            tsv(&issue.modid),
            issue.declared_by.as_deref().map(tsv).unwrap_or_default(),
            issue
                .relation_kind
                .map(relation_kind)
                .unwrap_or_default(),
            issue
                .version_requirement
                .as_ref()
                .map(|constraint| tsv(&format_version(constraint)))
                .unwrap_or_default(),
            candidate_state(&issue.candidate_state),
        )
        .context("failed to write dependency check TSV row")?;
    }
    stdout
        .flush()
        .context("failed to flush dependency check output")
}

/// Writes a concise non-zero failure summary to stderr without polluting stdout.
pub(crate) fn write_failure_summary(
    issue_count: usize,
    identification_failures: usize,
    allow_incomplete: bool,
    stderr: &mut impl Write,
) -> Result<()> {
    let style = OutputStyle::stderr();
    let incomplete = identification_failures > 0 && !allow_incomplete;
    let message = match (issue_count > 0, incomplete) {
        (true, true) => rich!(
            "[Check failed:](danger) {issue_count} problem(s) and {identification_failures} identification failure(s)."
        ),
        (true, false) if identification_failures > 0 => rich!(
            "[Check failed:](danger) {issue_count} problem(s) ({identification_failures} identification failure(s) ignored)."
        ),
        (true, false) => rich!("[Check failed:](danger) {issue_count} problem(s) found."),
        (false, true) => rich!(
            "[Check failed:](danger) {identification_failures} identification failure(s) (pass `--allow-incomplete` to ignore)."
        ),
        (false, false) => return Ok(()),
    };
    writeln!(stderr, "{}", line(&message, &style))
        .context("failed to write dependency check summary")?;
    stderr
        .flush()
        .context("failed to flush dependency check summary")
}

fn issue_kind(kind: ProblemKind) -> &'static str {
    match kind {
        ProblemKind::DuplicatePrimary => "duplicate_primary",
        ProblemKind::MissingDependency => "missing_dependency",
        ProblemKind::IncompatibleVersion => "incompatible_version",
        ProblemKind::UnverifiedDependency => "unverified_dependency",
        ProblemKind::ConflictDetected => "conflict_detected",
        ProblemKind::UnverifiedConflict => "unverified_conflict",
    }
}

fn relation_kind(kind: DependencyKind) -> &'static str {
    match kind {
        DependencyKind::Required => "required",
        DependencyKind::Optional => "optional",
        DependencyKind::Recommended => "recommended",
        DependencyKind::Suggested => "suggested",
        DependencyKind::Breaks => "breaks",
        DependencyKind::Conflicts => "conflicts",
    }
}

fn candidate_state(state: &CandidateState) -> String {
    match state {
        CandidateState::Missing => "missing".to_owned(),
        CandidateState::PrimaryDuplicates { count } => format!("duplicate_primary:{count}"),
        CandidateState::Unmatched { candidates } => format!("unmatched:{candidates}"),
        CandidateState::Matched { candidates } => format!("matched:{candidates}"),
        CandidateState::Unknown { candidates } => format!("unknown:{candidates}"),
    }
}
