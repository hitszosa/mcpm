//! Shared Console summaries for mod scanning: loader-filtered files and metadata cache reuse.

use std::io::{self, Write};

use kacco::operations::mods::loading::scan::CacheSummary;

use crate::{display::console::ConsoleWriter, output::ConsoleMode};

/// Formats the canonical metadata cache reuse summary line shared by Console and TUI views.
pub(crate) fn cache_summary_line(summary: CacheSummary) -> String {
    format!(
        "{} fully cached · {} partially cached · {} total items",
        summary.fully_cached, summary.partially_cached, summary.total
    )
}

/// Writes the loader-filtered ignored files summary in Console mode (`Interactive` or `Plain`).
pub(crate) fn write_loader_filtered(
    out: &mut impl Write,
    count: usize,
    filenames: &[String],
    mode: ConsoleMode,
) -> io::Result<()> {
    if count == 0 {
        return Ok(());
    }
    let style = mode.style();
    let noun = if count == 1 { "file" } else { "files" };
    let hint = format!(
        "({count} {noun} ignored due to no mod declarations recognized by the selected loaders)"
    );
    let mut console = ConsoleWriter::new(out);
    writeln!(console)?;
    writeln!(console, "{}", style.muted(&hint))?;
    let mut sub = console.subwriter();
    for filename in filenames {
        // Debug formatting quotes filenames and escapes terminal control characters.
        writeln!(sub, "{}", style.muted(format!("{filename:?}")))?;
    }
    Ok(())
}

/// Writes the metadata cache reuse summary line in Console mode (`Interactive` or `Plain`).
pub(crate) fn write_cache_summary(
    out: &mut impl Write,
    summary: CacheSummary,
    mode: ConsoleMode,
) -> io::Result<()> {
    let style = mode.style();
    writeln!(out)?;
    writeln!(out, "{}", style.muted(cache_summary_line(summary)))
}
