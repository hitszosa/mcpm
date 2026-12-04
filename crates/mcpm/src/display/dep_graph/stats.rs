//! Console summary and Raw single-row 7-column TSV formatting for `dep-graph stats`.

use std::io::Write;

use anyhow::{Context, Result};
use mcpm_backend::operations::mods::dep_graph::Statistics;

use crate::{display::style::OutputStyle, terminal};

const RAW_HEADERS: &str =
    "nodes\tprimary\tnested\texternal\tedges\tempty_nodes\tidentification_failures";

/// Renders dependency graph statistics according to the active Console or Raw mode.
pub(crate) fn write_output(
    stats: &Statistics,
    headers: bool,
    stdout: &mut impl Write,
) -> Result<()> {
    if terminal::stdout_is_tty() {
        write_console(stats, stdout)
    } else {
        write_raw(stats, headers, stdout)
    }
}

/// Writes human-readable multi-line statistics for Console mode.
pub(crate) fn write_console(stats: &Statistics, stdout: &mut impl Write) -> Result<()> {
    let style = OutputStyle::new();
    let total_candidates = stats.external + stats.primary + stats.nested;
    writeln!(
        stdout,
        "{} {}",
        style.muted("Nodes:"),
        style.important(stats.nodes)
    )
    .context("failed to write dependency graph statistics")?;
    writeln!(
        stdout,
        "{} {} {}",
        style.muted("Candidates:"),
        style.important(total_candidates),
        style.muted(format!(
            "(primary: {}, nested: {}, external: {})",
            stats.primary, stats.nested, stats.external
        ))
    )
    .context("failed to write dependency graph statistics")?;
    writeln!(
        stdout,
        "{} {}",
        style.muted("Edges:"),
        style.important(stats.edges)
    )
    .context("failed to write dependency graph statistics")?;
    writeln!(
        stdout,
        "{} {}",
        style.muted("Empty nodes:"),
        style.important(stats.empty_nodes)
    )
    .context("failed to write dependency graph statistics")?;
    writeln!(
        stdout,
        "{} {}",
        style.muted("Identification failures:"),
        if stats.identification_failures > 0 {
            style.warning(stats.identification_failures)
        } else {
            style.important(stats.identification_failures)
        }
    )
    .context("failed to write dependency graph statistics")?;
    stdout
        .flush()
        .context("failed to flush dependency graph statistics")
}

/// Writes single-row 7-column Raw TSV statistics.
pub(crate) fn write_raw(
    stats: &Statistics,
    headers: bool,
    stdout: &mut impl Write,
) -> Result<()> {
    if headers {
        writeln!(stdout, "{RAW_HEADERS}")
            .context("failed to write dependency graph statistics headers")?;
    }
    writeln!(
        stdout,
        "{}\t{}\t{}\t{}\t{}\t{}\t{}",
        stats.nodes,
        stats.primary,
        stats.nested,
        stats.external,
        stats.edges,
        stats.empty_nodes,
        stats.identification_failures
    )
    .context("failed to write dependency graph statistics")?;
    stdout
        .flush()
        .context("failed to flush dependency graph statistics")
}
