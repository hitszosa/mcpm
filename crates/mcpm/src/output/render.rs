//! Unified non-interactive Console rendering trait and format dispatch helpers.
//!
//! Each command's `crate::output::*` module owns its unified output model and implements
//! [`ToConsole`] (using the pure UI framework primitives in `crate::display::*`), [`ToTsv`],
//! and [`ToJson`] together in one place.

use std::io::{self, Write};

use crate::display::style::OutputStyle;

use super::{
    json::{self, ToJson},
    mode::OutputFormat,
    policy::{ConsoleMode, console_mode},
    tsv::ToTsv,
};

impl ConsoleMode {
    /// Returns the semantic [`OutputStyle`] appropriate for this stdout Console layout.
    pub(crate) fn style(self) -> OutputStyle {
        match self {
            Self::Interactive => OutputStyle::new(),
            Self::Plain => OutputStyle::plain(),
        }
    }
}

/// Renders a single output data model for Console output (`Interactive` or `Plain`).
pub(crate) trait ToConsole {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()>;
}

/// Dispatches a `[Console, Json]` output model to its active non-interactive format.
pub(crate) fn render_console_json<T>(
    out: &mut impl Write,
    value: &T,
    format: OutputFormat,
) -> io::Result<()>
where
    T: ToConsole + ToJson + ?Sized,
{
    match format {
        OutputFormat::Console => value.to_console(out, console_mode()),
        OutputFormat::Json => json::write_value(out, value),
        OutputFormat::Tsv | OutputFormat::Tui => {
            unreachable!("render_console_json called with unsupported format {format:?}")
        }
    }
}

/// Dispatches a `[Console, Tsv, Json]` output model to its active non-interactive format.
pub(crate) fn render_table<T>(
    out: &mut impl Write,
    value: &T,
    format: OutputFormat,
    columns: &[T::Column],
    headers: bool,
) -> io::Result<()>
where
    T: ToConsole + ToTsv + ToJson + ?Sized,
{
    match format {
        OutputFormat::Console => value.to_console(out, console_mode()),
        OutputFormat::Tsv => value.to_tsv(out, columns, headers),
        OutputFormat::Json => json::write_value(out, value),
        OutputFormat::Tui => {
            unreachable!("render_table called with unsupported format {format:?}")
        }
    }
}
