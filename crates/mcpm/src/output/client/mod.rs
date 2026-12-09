//! Output contracts and Console/TSV/JSON renderers for `mcpmc` (`list`, `check`, `launch`).

// Imports

use std::{
    io::{self, Write},
    path::Path,
};

use crate::{
    display::style::OutputStyle,
    output::{ConsoleMode, OutputFormat, stderr_console_mode},
};

// Modules

pub(crate) mod check;
pub(crate) mod launch;
pub(crate) mod list;

/// Writes a quiet hint to `stderr` when the Minecraft root was inferred from an ancestor
/// `.minecraft` directory. Suppressed in `Tsv` and `Json` modes to keep machine channels pure.
pub(crate) fn write_inferred_root(
    out: &mut impl Write,
    path: &Path,
    command: &str,
    format: OutputFormat,
) -> io::Result<()> {
    if format != OutputFormat::Console {
        return Ok(());
    }
    let style = OutputStyle::stderr();
    writeln!(
        out,
        "{}",
        style.muted(format!(
            "Using Minecraft root {path:?}; use `{command}` to use the current directory."
        ))
    )?;
    if stderr_console_mode() == ConsoleMode::Interactive {
        writeln!(out)?;
    }
    Ok(())
}
