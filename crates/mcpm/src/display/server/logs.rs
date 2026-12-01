//! Console and Raw presentation for `mcpm logs`; reuses shared log-header styling and UTF-8/ANSI decoding.

use std::io::{self, Write};

use anyhow::Result;
use mcpm_backend::operations::server::shim::{Gap, Source};
use mcpm_rich::Role;

use super::{log, text};
use crate::{
    display::style::OutputStyle,
    terminal, theme,
};

/// Stateful formatter for non-interactive server log output in Console or Raw mode.
pub(crate) struct LogsWriter {
    raw: bool,
    streams: [text::Stream; 2],
    formatting: [log::Formatting; 2],
}

impl LogsWriter {
    pub(crate) fn new() -> Self {
        Self {
            raw: !terminal::stdout_is_tty(),
            streams: Default::default(),
            formatting: Default::default(),
        }
    }

    pub(crate) fn push(&mut self, source: Source, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        if self.raw {
            let mut stdout = io::stdout().lock();
            stdout.write_all(bytes)?;
            stdout.flush()?;
            return Ok(());
        }
        let idx = source_index(source);
        let formatting = &mut self.formatting[idx];
        self.streams[idx].feed(bytes, |line_text, first, newline| {
            write_console_fragment(source, formatting, line_text, first, newline)
        })
    }

    pub(crate) fn finish_source(&mut self, source: Source) -> Result<()> {
        if self.raw {
            return Ok(());
        }
        let idx = source_index(source);
        let formatting = &mut self.formatting[idx];
        self.streams[idx].finish(|line_text, first, _| {
            write_console_fragment(source, formatting, line_text, first, true)
        })
    }

    pub(crate) fn finish_all(&mut self) -> Result<()> {
        self.finish_source(Source::Stdout)?;
        self.finish_source(Source::Stderr)
    }

    pub(crate) fn gap(&mut self, gap: &Gap) -> Result<()> {
        self.finish_all()?;
        let mut stderr = io::stderr().lock();
        if self.raw {
            writeln!(
                stderr,
                "output gap {}..{} (retention exceeded)",
                gap.from, gap.to
            )?;
        } else {
            let style = OutputStyle::stderr();
            writeln!(
                stderr,
                "{} {}",
                style.warning("Warning:"),
                style.muted(format_args!(
                    "output gap {}..{} (retention exceeded)",
                    gap.from, gap.to
                ))
            )?;
        }
        stderr.flush()?;
        Ok(())
    }

    pub(crate) fn cursor(&self, cursor: u64, run_id: &str) -> Result<()> {
        let mut stderr = io::stderr().lock();
        if self.raw {
            writeln!(stderr, "cursor={cursor}\trun_id={run_id}")?;
        } else {
            let style = OutputStyle::stderr();
            writeln!(
                stderr,
                "{} {} {}",
                style.muted("Cursor:"),
                style.normal(cursor),
                style.muted(format_args!("(run {run_id})"))
            )?;
        }
        stderr.flush()?;
        Ok(())
    }
}

fn source_index(source: Source) -> usize {
    usize::from(source == Source::Stderr)
}

fn write_console_fragment(
    source: Source,
    formatting: &mut log::Formatting,
    line_text: &str,
    first: bool,
    newline: bool,
) -> Result<()> {
    let fragment = formatting.fragment(line_text, first, newline);
    let mut stdout = io::stdout().lock();
    let color = terminal::stdout_color_enabled();
    if source == Source::Stderr && first {
        if color {
            write!(stdout, "{}", theme::console(Role::Muted).style("[java stderr] "))?;
        } else {
            stdout.write_all(b"[java stderr] ")?;
        }
    }
    log::write(&mut stdout, line_text, &fragment, color, false)?;
    if newline {
        writeln!(stdout)?;
    }
    stdout.flush()?;
    Ok(())
}
