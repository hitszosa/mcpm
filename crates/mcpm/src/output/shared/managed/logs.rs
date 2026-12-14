//! Unified output contract for `mcpm [node] logs` (`Console` Interactive/Plain, snapshot JSON
//! object, and `-f` NDJSON event stream) plus the shared [`LogLineFramer`].

use std::{
    io::{self, Write},
    path::Path,
};

use anyhow::Result;
use kacco::{
    operations::shim::{Gap, Source},
    workspace::HostDomain,
};
use kacco_rich::Role;

use super::log_format as log;
use crate::{
    display::{style::OutputStyle, text},
    output::{self, ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson},
    theme,
};

const MAX_LOG_LINE_BYTES: usize = 8192;

/// Optional filter limiting which Java output streams are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SourceFilter {
    #[default]
    All,
    Stdout,
    Stderr,
}

impl SourceFilter {
    pub(crate) fn matches(self, source: Source) -> bool {
        match self {
            Self::All => true,
            Self::Stdout => source == Source::Stdout,
            Self::Stderr => source == Source::Stderr,
        }
    }
}

/// Supported output modes for `mcpm [node] logs` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified snapshot output model for non-follow `mcpm [node] logs`.
pub(crate) struct Output<'a> {
    pub(crate) run_id: &'a str,
    pub(crate) domain: HostDomain,
    pub(crate) server: &'a Path,
    pub(crate) source_filter: SourceFilter,
    pub(crate) oldest_cursor: u64,
    pub(crate) latest_cursor: u64,
    pub(crate) cursor: u64,
    pub(crate) gaps: Vec<json::LogGapRange>,
    pub(crate) entries: Vec<json::LogEntry>,
}

/// Stable JSON wire specifications for `mcpm [node] logs --json` (snapshot Object and `-f` NDJSON).
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug, Clone, PartialEq, Eq)]
        #![json(serialize_only)]

        /// Monotonic byte cursor gap when log retention evicted unseen bytes.
        pub(crate) struct LogGapRange {
            from: u64,
            to: u64,
        }

        /// One UTF-8 decoded logical log line shared by `logs` and `attach --json`.
        pub(crate) struct LogEntry {
            seq: u64,
            source: String,
            text: String,
            terminated: bool,
        }

        /// Top-level JSON object for non-follow `mcpm [node] logs --json`.
        pub(crate) struct LogsSnapshot {
            run_id: String,
            domain: String,
            server: String,
            source_filter: String,
            oldest_cursor: u64,
            latest_cursor: u64,
            cursor: u64,
            gaps: [LogGapRange],
            entries: [LogEntry],
        }

        /// NDJSON event stream for `mcpm [node] logs -f --json`.
        #[serde(tag = "event", rename_all = "snake_case")]
        pub(crate) enum LogsEvent {
            Log(LogEntry),
            Gap(LogGapRange),
            End {
                run_id: String,
                domain: String,
                cursor: u64,
                finished: bool,
                interrupted: bool,
            },
        }
    }

    impl JsonOutput for LogGapRange {}
    impl JsonOutput for LogEntry {}
    impl JsonOutput for LogsSnapshot {}
    impl JsonOutput for LogsEvent {}
}

impl StableLabel for Source {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Stdout => "stdout",
            Self::Stderr => "stderr",
        }
    }
}

impl StableLabel for SourceFilter {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Stdout => "stdout",
            Self::Stderr => "stderr",
        }
    }
}

impl ToJson for Gap {
    type Spec = json::LogGapRange;

    fn to_json(&self) -> Self::Spec {
        json::LogGapRange {
            from: self.from,
            to: self.to,
        }
    }
}

impl ToJson for Output<'_> {
    type Spec = json::LogsSnapshot;

    fn to_json(&self) -> Self::Spec {
        json::LogsSnapshot {
            run_id: self.run_id.to_owned(),
            domain: self.domain.stable_label().to_owned(),
            server: self.server.to_string_lossy().into_owned(),
            source_filter: self.source_filter.stable_label().to_owned(),
            oldest_cursor: self.oldest_cursor,
            latest_cursor: self.latest_cursor,
            cursor: self.cursor,
            gaps: self.gaps.clone(),
            entries: self.entries.clone(),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let color = mode == ConsoleMode::Interactive && output::stdout_color_enabled();
        let mut formatting = [log::Formatting::default(), log::Formatting::default()];
        for entry in &self.entries {
            let is_stderr = entry.source == "stderr";
            let idx = usize::from(is_stderr);
            let cleaned = text::clean(&entry.text);
            let fragment = formatting[idx].fragment(&cleaned, true, true);
            if is_stderr {
                write_stderr_prefix(out, color)?;
            }
            log::write(out, &cleaned, &fragment, color, false)?;
            writeln!(out)?;
        }
        Ok(())
    }
}

/// Single-source-of-truth byte-to-logical-line framer shared by `logs --json` and `attach --json`.
///
/// Splits incoming per-source byte chunks on `\n` (stripping trailing `\r\n` / `\n`), tracks each
/// logical line's starting monotonic `seq`, splits lines exceeding `8192` bytes with
/// `terminated: false` on UTF-8 boundaries, and flushes unterminated remainders on
/// [`Self::finish_source`] / gap / EOF.
#[derive(Default)]
pub(crate) struct LogLineFramer {
    partial: [Vec<u8>; 2],
    partial_seq: [Option<u64>; 2],
}

impl LogLineFramer {
    pub(crate) fn push(
        &mut self,
        source: Source,
        seq: u64,
        bytes: &[u8],
        emit: &mut impl FnMut(json::LogEntry) -> Result<()>,
    ) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let idx = source_index(source);
        let mut offset = 0usize;
        while offset < bytes.len() {
            let remaining = &bytes[offset..];
            if self.partial[idx].is_empty() {
                self.partial_seq[idx] = Some(seq + offset as u64);
            }
            if let Some(nl_pos) = remaining.iter().position(|&b| b == b'\n') {
                let piece = &remaining[..nl_pos];
                self.append_bounded(source, piece, emit)?;
                if self.partial[idx].last() == Some(&b'\r') {
                    self.partial[idx].pop();
                }
                let line_bytes = std::mem::take(&mut self.partial[idx]);
                let line_seq = self.partial_seq[idx]
                    .take()
                    .unwrap_or(seq + offset as u64);
                emit(json::LogEntry {
                    seq: line_seq,
                    source: source.stable_label().to_owned(),
                    text: String::from_utf8_lossy(&line_bytes).into_owned(),
                    terminated: true,
                })?;
                offset += nl_pos + 1;
            } else {
                self.append_bounded(source, remaining, emit)?;
                break;
            }
        }
        Ok(())
    }

    pub(crate) fn finish_source(
        &mut self,
        source: Source,
        emit: &mut impl FnMut(json::LogEntry) -> Result<()>,
    ) -> Result<()> {
        let idx = source_index(source);
        if self.partial[idx].is_empty() {
            self.partial_seq[idx] = None;
            return Ok(());
        }
        let line_bytes = std::mem::take(&mut self.partial[idx]);
        let line_seq = self.partial_seq[idx].take().unwrap_or(0);
        emit(json::LogEntry {
            seq: line_seq,
            source: source.stable_label().to_owned(),
            text: String::from_utf8_lossy(&line_bytes).into_owned(),
            terminated: false,
        })
    }

    pub(crate) fn finish_all(
        &mut self,
        emit: &mut impl FnMut(json::LogEntry) -> Result<()>,
    ) -> Result<()> {
        self.finish_source(Source::Stdout, emit)?;
        self.finish_source(Source::Stderr, emit)
    }

    pub(crate) fn reset(&mut self) {
        self.partial = Default::default();
        self.partial_seq = Default::default();
    }

    fn append_bounded(
        &mut self,
        source: Source,
        mut slice: &[u8],
        emit: &mut impl FnMut(json::LogEntry) -> Result<()>,
    ) -> Result<()> {
        let idx = source_index(source);
        while !slice.is_empty() {
            let room = MAX_LOG_LINE_BYTES.saturating_sub(self.partial[idx].len());
            if room == 0 {
                self.flush_bounded_chunk(source, emit)?;
                continue;
            }
            let take = slice.len().min(room);
            self.partial[idx].extend_from_slice(&slice[..take]);
            slice = &slice[take..];
            if self.partial[idx].len() >= MAX_LOG_LINE_BYTES && !slice.is_empty() {
                self.flush_bounded_chunk(source, emit)?;
            }
        }
        Ok(())
    }

    fn flush_bounded_chunk(
        &mut self,
        source: Source,
        emit: &mut impl FnMut(json::LogEntry) -> Result<()>,
    ) -> Result<()> {
        let idx = source_index(source);
        let split = utf8_safe_split(&self.partial[idx]);
        let chunk: Vec<u8> = self.partial[idx].drain(..split).collect();
        let line_seq = self.partial_seq[idx].unwrap_or(0);
        self.partial_seq[idx] = Some(line_seq + split as u64);
        emit(json::LogEntry {
            seq: line_seq,
            source: source.stable_label().to_owned(),
            text: String::from_utf8_lossy(&chunk).into_owned(),
            terminated: false,
        })
    }
}

/// Streaming Console writer for `mcpm [node] logs` (both snapshot and `-f`).
///
/// Honors [`ConsoleMode`] uniformly through `text::Stream` sanitization (never emitting raw
/// uncleaned bytes) and prefixes `Source::Stderr` lines with `[java stderr] ` in both layouts.
pub(crate) struct LogsConsoleWriter {
    mode: ConsoleMode,
    run_id: String,
    streams: [text::Stream; 2],
    formatting: [log::Formatting; 2],
}

impl LogsConsoleWriter {
    pub(crate) fn new(run_id: String) -> Self {
        Self {
            mode: output::console_mode(),
            run_id,
            streams: Default::default(),
            formatting: Default::default(),
        }
    }

    pub(crate) fn push(&mut self, source: Source, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let idx = source_index(source);
        let mode = self.mode;
        let formatting = &mut self.formatting[idx];
        self.streams[idx].feed(bytes, |line_text, first, newline| {
            write_console_fragment(mode, source, formatting, line_text, first, newline)
        })
    }

    pub(crate) fn finish_source(&mut self, source: Source) -> Result<()> {
        let idx = source_index(source);
        let mode = self.mode;
        let formatting = &mut self.formatting[idx];
        self.streams[idx].finish(|line_text, first, _| {
            write_console_fragment(mode, source, formatting, line_text, first, true)
        })
    }

    pub(crate) fn finish_all(&mut self) -> Result<()> {
        self.finish_source(Source::Stdout)?;
        self.finish_source(Source::Stderr)
    }

    pub(crate) fn gap(&mut self, gap: &Gap) -> Result<()> {
        self.finish_all()?;
        let mut stderr = io::stderr().lock();
        match self.mode {
            ConsoleMode::Interactive => {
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
            ConsoleMode::Plain => {
                writeln!(
                    stderr,
                    "output gap {}..{} (retention exceeded)",
                    gap.from, gap.to
                )?;
            }
        }
        stderr.flush()?;
        Ok(())
    }

    pub(crate) fn cursor(&self, cursor: u64) -> Result<()> {
        let mut stderr = io::stderr().lock();
        match self.mode {
            ConsoleMode::Interactive => {
                let style = OutputStyle::stderr();
                writeln!(
                    stderr,
                    "{} {} {}",
                    style.muted("Cursor:"),
                    style.normal(cursor),
                    style.muted(format_args!("(run {})", self.run_id))
                )?;
            }
            ConsoleMode::Plain => {
                writeln!(stderr, "cursor={cursor}\trun_id={}", self.run_id)?;
            }
        }
        stderr.flush()?;
        Ok(())
    }
}

fn source_index(source: Source) -> usize {
    usize::from(source == Source::Stderr)
}

fn utf8_safe_split(buf: &[u8]) -> usize {
    let mut split = buf.len();
    let min = buf.len().saturating_sub(3);
    while split > min && (buf[split - 1] & 0b1100_0000) == 0b1000_0000 {
        split -= 1;
    }
    if split > min && split < buf.len() && (buf[split - 1] & 0b1100_0000) == 0b1100_0000 {
        split -= 1;
    }
    if split == 0 { buf.len() } else { split }
}

fn write_stderr_prefix(out: &mut impl Write, color: bool) -> io::Result<()> {
    if color {
        write!(out, "{}", theme::console(Role::Muted).style("[java stderr] "))
    } else {
        out.write_all(b"[java stderr] ")
    }
}

fn write_console_fragment(
    mode: ConsoleMode,
    source: Source,
    formatting: &mut log::Formatting,
    line_text: &str,
    first: bool,
    newline: bool,
) -> Result<()> {
    let fragment = formatting.fragment(line_text, first, newline);
    let mut stdout = io::stdout().lock();
    let color = mode == ConsoleMode::Interactive && output::stdout_color_enabled();
    if source == Source::Stderr && first {
        write_stderr_prefix(&mut stdout, color)?;
    }
    log::write(&mut stdout, line_text, &fragment, color, false)?;
    if newline {
        writeln!(stdout)?;
    }
    stdout.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framer_splits_crlf_tracks_seq_and_handles_unterminated_and_long_lines() {
        let mut framer = LogLineFramer::default();
        let mut out = Vec::new();
        let mut collect = |entry: json::LogEntry| {
            out.push(entry);
            Ok(())
        };

        // Split \r\n across chunks and interleave stderr.
        framer
            .push(Source::Stdout, 10, b"first\r", &mut collect)
            .unwrap();
        framer
            .push(Source::Stderr, 16, b"err line\n", &mut collect)
            .unwrap();
        framer
            .push(Source::Stdout, 25, b"\npartial", &mut collect)
            .unwrap();
        framer.finish_all(&mut collect).unwrap();

        assert_eq!(
            out,
            vec![
                json::LogEntry {
                    seq: 16,
                    source: "stderr".into(),
                    text: "err line".into(),
                    terminated: true,
                },
                json::LogEntry {
                    seq: 10,
                    source: "stdout".into(),
                    text: "first".into(),
                    terminated: true,
                },
                json::LogEntry {
                    seq: 26,
                    source: "stdout".into(),
                    text: "partial".into(),
                    terminated: false,
                },
            ]
        );

        // Long line splits at MAX_LOG_LINE_BYTES with terminated=false then final terminated=true.
        let mut long_out = Vec::new();
        let long = format!("{}\n", "a".repeat(MAX_LOG_LINE_BYTES + 10));
        framer
            .push(Source::Stdout, 100, long.as_bytes(), &mut |entry| {
                long_out.push(entry);
                Ok(())
            })
            .unwrap();
        assert_eq!(long_out.len(), 2);
        assert_eq!(long_out[0].seq, 100);
        assert!(!long_out[0].terminated);
        assert_eq!(long_out[0].text.len(), MAX_LOG_LINE_BYTES);
        assert_eq!(long_out[1].seq, 100 + MAX_LOG_LINE_BYTES as u64);
        assert!(long_out[1].terminated);
        assert_eq!(long_out[1].text.len(), 10);
    }
}
