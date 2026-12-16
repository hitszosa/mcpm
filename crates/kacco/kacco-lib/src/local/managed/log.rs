//! Console log header parsing, ANSI/carriage-return normalization, and dialect-aware
//! incremental scanning for managed Minecraft server and Velocity proxy lifecycle events.

use std::{borrow::Cow, ops::Range};

const MAX_TIMESTAMP_BYTES: usize = 64;
const MAX_SCAN_LINE_BYTES: usize = 4096;
const GENERATING_CHUNKS_PREFIX: &str = "Preparing spawn area: ";
const DONE_PREFIX: &str = "Done (";
const MC_DONE_SUFFIX: &str = r#"s)! For help, type "help""#;
const MC_DONE_LEGACY_OR_QUESTION: &str = r#" or "?""#;
const MC_STOPPING_BODY: &str = "Stopping server";
const VELOCITY_DONE_SUFFIX: &str = "s)!";
const VELOCITY_STOPPING_BODY: &str = "Shutting down the proxy...";
const CRASH_REPORT_MARKER: &str = "This crash report has been saved to:";

/// Console log dialect controlling which lifecycle milestones and crash notices are recognized.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum LogDialect {
    /// Vanilla, Fabric, Forge, NeoForge, Spigot, Paper, Purpur, and Folia servers.
    #[default]
    MinecraftServer,
    /// PaperMC Velocity proxy (`Done (<time>s)!`, `Shutting down the proxy...`; no chunks/crash reports).
    Velocity,
}

/// Recognized severity level from a managed Java console log header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
    Fatal,
}

impl LogLevel {
    /// Returns `true` for severity levels Minecraft uses for crash notices (`ERROR`, `FATAL`, `SEVERE`).
    pub const fn is_error_or_fatal(self) -> bool {
        matches!(self, Self::Error | Self::Fatal)
    }

    fn parse(token: &str) -> Option<Self> {
        match token {
            "TRACE" => Some(Self::Trace),
            "DEBUG" => Some(Self::Debug),
            "INFO" => Some(Self::Info),
            "WARN" | "WARNING" => Some(Self::Warn),
            "ERROR" | "SEVERE" => Some(Self::Error),
            "FATAL" => Some(Self::Fatal),
            _ => None,
        }
    }
}

/// Parsed console log header anchored at byte 0 of an ANSI-clean line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogHeader<'a> {
    /// Severity level parsed from the header.
    pub level: LogLevel,
    /// Byte range of the level segment to highlight:
    /// - `[Server thread/INFO]`, `[WARN]`, or `[SEVERE]` for standalone level blocks;
    /// - `INFO` / `ERROR` inside `[12:34:56 ERROR]` for combined Paper/Spigot/Velocity headers.
    pub level_span: Range<usize>,
    /// End byte offset of the primary header bracket block (includes the closing `]`
    /// for combined `[time LEVEL]` headers, equals `level_span.end` otherwise).
    pub prefix_end: usize,
    /// Byte offset where the log message body begins after the header and its separator.
    pub body_start: usize,
    /// Log message body slice after the stripped header.
    pub body: &'a str,
}

/// Lifecycle milestone recognized from a console log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerStatusEvent {
    /// Spawn chunk pre-generation progress (`Preparing spawn area: <0..=100>%`, MinecraftServer only).
    GeneratingChunks(u8),
    /// Startup completion (`Done (<time>s)! ...` for MinecraftServer or `Done (<time>s)!` for Velocity).
    Done,
    /// Shutdown initiation (`Stopping server` for MinecraftServer or `Shutting down the proxy...` for Velocity).
    Stopping,
}

/// Lifecycle and crash-report signals recognized from one fed console byte chunk.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ConsoleLogEvents {
    /// Highest-priority lifecycle event observed in this chunk
    /// (`Stopping` > `Done` > `GeneratingChunks`).
    pub status: Option<ServerStatusEvent>,
    /// Raw crash report paths emitted in this chunk, in arrival order (empty for Velocity).
    pub crash_reports: Vec<String>,
}

/// Bounded single-pass incremental scanner that extracts [`ServerStatusEvent`] and (for
/// [`LogDialect::MinecraftServer`]) crash report notices from raw console byte chunks.
///
/// Once [`ServerStatusEvent::Done`] is observed, chunk-generation lines are ignored; once
/// [`ServerStatusEvent::Stopping`] is observed (or marked from a sibling stream), status scanning
/// stops while Minecraft crash-report notice scanning continues until EOF.
#[derive(Debug, Default)]
pub struct ConsoleLogScanner {
    dialect: LogDialect,
    line: Vec<u8>,
    overflow: bool,
    done: bool,
    stopping: bool,
}

impl ConsoleLogScanner {
    /// Creates a scanner configured for a specific [`LogDialect`].
    pub fn with_dialect(dialect: LogDialect) -> Self {
        Self {
            dialect,
            ..Self::default()
        }
    }

    pub fn dialect(&self) -> LogDialect {
        self.dialect
    }

    pub fn is_done(&self) -> bool {
        self.done
    }

    pub fn is_stopping(&self) -> bool {
        self.stopping
    }

    /// Marks `Stopping` as already observed (e.g. on a sibling stream) so status scanning stops
    /// while Minecraft crash-report notice scanning continues.
    pub fn mark_stopping(&mut self) {
        self.stopping = true;
    }

    /// Feeds raw bytes from stdout or stderr and returns recognized status and crash-report events.
    pub fn feed(&mut self, chunk: &[u8]) -> ConsoleLogEvents {
        let mut events = ConsoleLogEvents::default();
        for segment in chunk.split_inclusive(|&byte| byte == b'\n') {
            if let Some(body) = segment.strip_suffix(b"\n") {
                if !self.overflow && self.line.len() + body.len() <= MAX_SCAN_LINE_BYTES {
                    self.line.extend_from_slice(body);
                    let raw = std::mem::take(&mut self.line);
                    self.scan_line(&raw, &mut events);
                    self.line = raw;
                }
                self.line.clear();
                self.overflow = false;
            } else if !self.overflow {
                if self.line.len() + segment.len() <= MAX_SCAN_LINE_BYTES {
                    self.line.extend_from_slice(segment);
                } else {
                    self.line.clear();
                    self.overflow = true;
                }
            }
        }
        events
    }

    /// Flushes any trailing unterminated line buffered at EOF.
    pub fn finish(&mut self) -> ConsoleLogEvents {
        let mut events = ConsoleLogEvents::default();
        if !self.overflow && !self.line.is_empty() {
            let raw = std::mem::take(&mut self.line);
            self.scan_line(&raw, &mut events);
            self.line = raw;
        }
        self.line.clear();
        self.overflow = false;
        events
    }

    fn scan_line(&mut self, raw: &[u8], events: &mut ConsoleLogEvents) {
        match self.dialect {
            LogDialect::MinecraftServer => {
                if self.stopping {
                    if !contains_bytes(raw, CRASH_REPORT_MARKER.as_bytes()) {
                        return;
                    }
                } else if self.done
                    && !contains_bytes(raw, MC_STOPPING_BODY.as_bytes())
                    && !contains_bytes(raw, CRASH_REPORT_MARKER.as_bytes())
                {
                    return;
                }
            }
            LogDialect::Velocity => {
                if self.stopping {
                    return;
                }
                if self.done && !contains_bytes(raw, VELOCITY_STOPPING_BODY.as_bytes()) {
                    return;
                }
            }
        }

        let text = String::from_utf8_lossy(raw);
        let clean = clean_console_line(&text);
        let Some(header) = parse_header(&clean) else {
            return;
        };
        if self.dialect == LogDialect::MinecraftServer
            && let Some(path) = parse_crash_report_header(&header)
        {
            events.crash_reports.push(path.to_owned());
            return;
        }
        if !self.stopping
            && let Some(event) = parse_status_header(&header, self.dialect)
        {
            match event {
                ServerStatusEvent::Stopping => {
                    self.stopping = true;
                    events.status = Some(ServerStatusEvent::Stopping);
                }
                ServerStatusEvent::Done => {
                    if !self.done {
                        self.done = true;
                        events.status = Some(ServerStatusEvent::Done);
                    }
                }
                ServerStatusEvent::GeneratingChunks(_) => {
                    if !self.done {
                        events.status = Some(event);
                    }
                }
            }
        }
    }
}

/// Strips ANSI escape sequences and resolves terminal carriage-return overwrites (e.g. JLine
/// `> \r  \r\x1b[32m[21:45:58] ...`), returning the visible logical line suitable for
/// [`parse_header`].
pub fn clean_console_line(line: &str) -> Cow<'_, str> {
    fn resolve_cr(clean: &str) -> &str {
        let without_lf = clean.strip_suffix('\n').unwrap_or(clean);
        let trimmed = without_lf.trim_end_matches('\r');
        match trimmed.rsplit_once('\r') {
            Some((_, tail)) => tail,
            None => trimmed,
        }
    }
    match strip_ansi(line) {
        Cow::Borrowed(clean) => Cow::Borrowed(resolve_cr(clean)),
        Cow::Owned(clean) => {
            let visible = resolve_cr(&clean);
            if visible.len() == clean.len() {
                Cow::Owned(clean)
            } else {
                Cow::Owned(visible.to_owned())
            }
        }
    }
}

/// Recognizes Minecraft's spawn chunk generation progress, startup `Done!` notices, and
/// `Stopping server` shutdown notices via strict full-line matching on the parsed `INFO` message
/// body across Vanilla, Fabric, Forge, NeoForge, Spigot, Paper, Purpur, and Folia (`1.2.5–26.3+`).
pub fn parse_server_status(line: &str) -> Option<ServerStatusEvent> {
    parse_status_for_dialect(line, LogDialect::MinecraftServer)
}

/// Recognizes lifecycle status milestones for a specific [`LogDialect`].
pub fn parse_status_for_dialect(line: &str, dialect: LogDialect) -> Option<ServerStatusEvent> {
    let clean = clean_console_line(line);
    let header = parse_header(&clean)?;
    parse_status_header(&header, dialect)
}

fn parse_status_header(header: &LogHeader<'_>, dialect: LogDialect) -> Option<ServerStatusEvent> {
    if header.level != LogLevel::Info {
        return None;
    }
    match dialect {
        LogDialect::MinecraftServer => {
            let body = header.body.trim_end();
            if body == MC_STOPPING_BODY {
                return Some(ServerStatusEvent::Stopping);
            }
            if let Some(progress) = parse_generating_chunks_body(body) {
                return Some(ServerStatusEvent::GeneratingChunks(progress));
            }
            if is_mc_done_body(body) {
                return Some(ServerStatusEvent::Done);
            }
            None
        }
        LogDialect::Velocity => {
            let body = header.body.trim();
            if body == VELOCITY_STOPPING_BODY {
                return Some(ServerStatusEvent::Stopping);
            }
            if is_velocity_done_body(body) {
                return Some(ServerStatusEvent::Done);
            }
            None
        }
    }
}

fn parse_crash_report_header<'a>(header: &LogHeader<'a>) -> Option<&'a str> {
    if !header.level.is_error_or_fatal() {
        return None;
    }
    let path = header.body.strip_prefix(CRASH_REPORT_MARKER)?.trim();
    (!path.is_empty()).then_some(path)
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

/// Strips ANSI CSI, OSC, and ESC terminal escape sequences, avoiding allocation when none exist.
pub fn strip_ansi(input: &str) -> Cow<'_, str> {
    if !input.as_bytes().contains(&0x1b) {
        return Cow::Borrowed(input);
    }
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\x1b' {
            output.push(ch);
            continue;
        }
        match chars.peek().copied() {
            Some('[') => {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            Some(']') => {
                chars.next();
                while let Some(next) = chars.next() {
                    if next == '\x07' {
                        break;
                    }
                    if next == '\x1b' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            Some(_) => {
                // Skip optional nF intermediate bytes (e.g. `\x1b(B`) and final byte.
                while let Some(&next) = chars.peek() {
                    chars.next();
                    if !(' '..='/').contains(&next) {
                        break;
                    }
                }
            }
            None => {}
        }
    }
    Cow::Owned(output)
}

/// Parses a console log header from an ANSI-clean logical line.
///
/// Recognizes Vanilla/Fabric/Quilt (`[time] [thread/LEVEL]:`), Paper/Spigot/Purpur/Velocity
/// (`[time LEVEL]:`), Forge/NeoForge/Sponge (`[date time] [thread/LEVEL] [logger]:`),
/// and legacy 1.6.4 JUL (`YYYY-MM-DD HH:MM:SS [SEVERE]`).
///
/// Intentionally conservative: unanchored lines, missing timestamps, unknown levels,
/// and anything past the header's `:` boundary are never treated as header tokens.
pub fn parse_header(line: &str) -> Option<LogHeader<'_>> {
    let first = *line.as_bytes().first()?;
    if first == b'[' {
        parse_bracketed_timestamp(line)
    } else if first.is_ascii_digit() {
        parse_unbracketed_timestamp(line)
    } else {
        None
    }
}

fn parse_bracketed_timestamp(line: &str) -> Option<LogHeader<'_>> {
    let close = find_bracket_close(line, 0)?;
    let inner = &line[1..close];

    // Paper/Spigot/Velocity combined header: `[12:34:56 ERROR]: ...`
    if let Some((ts, level_str)) = inner.rsplit_once(' ')
        && let Some(level) = LogLevel::parse(level_str)
        && is_timestamp(ts)
    {
        let level_start = 1 + ts.len() + 1;
        let prefix_end = close + 1;
        let body_start = consume_simple_separator(line, prefix_end)?;
        return Some(LogHeader {
            level,
            level_span: level_start..close,
            prefix_end,
            body_start,
            body: &line[body_start..],
        });
    }

    if !is_timestamp(inner) {
        return None;
    }

    let after_ts = skip_horizontal_ws(line, close + 1)?;
    if !line[after_ts..].starts_with('[') {
        return None;
    }
    let level_close = find_bracket_close(line, after_ts)?;
    let (level, has_thread) = parse_level_block(&line[after_ts + 1..level_close])?;
    let prefix_end = level_close + 1;
    let body_start = consume_header_tail(line, prefix_end, has_thread)?;
    Some(LogHeader {
        level,
        level_span: after_ts..prefix_end,
        prefix_end,
        body_start,
        body: &line[body_start..],
    })
}

fn parse_unbracketed_timestamp(line: &str) -> Option<LogHeader<'_>> {
    let limit = line.floor_char_boundary(line.len().min(MAX_TIMESTAMP_BYTES + 2));
    let bracket_offset = line[..limit].find(" [")?;
    let ts = &line[..bracket_offset];
    if !is_timestamp(ts) {
        return None;
    }
    let block_start = bracket_offset + 1;
    let level_close = find_bracket_close(line, block_start)?;
    let (level, _) = parse_level_block(&line[block_start + 1..level_close])?;
    let prefix_end = level_close + 1;
    // JUL headers never carry a trailing `[logger]:` block.
    let body_start = consume_simple_separator(line, prefix_end)?;
    Some(LogHeader {
        level,
        level_span: block_start..prefix_end,
        prefix_end,
        body_start,
        body: &line[body_start..],
    })
}

/// Finds the matching `']'` for a `'['` at `open`, rejecting nested `'['` or line breaks.
fn find_bracket_close(line: &str, open: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    for (offset, &byte) in bytes[open + 1..].iter().enumerate() {
        match byte {
            b']' => return Some(open + 1 + offset),
            b'[' | b'\r' | b'\n' => return None,
            _ => {}
        }
    }
    None
}

fn skip_horizontal_ws(line: &str, start: usize) -> Option<usize> {
    let rest = &line.as_bytes()[start..];
    let count = rest
        .iter()
        .take_while(|&&byte| byte == b' ' || byte == b'\t')
        .count();
    (count > 0).then_some(start + count)
}

fn parse_level_block(inner: &str) -> Option<(LogLevel, bool)> {
    if let Some((thread, level_str)) = inner.rsplit_once('/') {
        if thread.is_empty() {
            return None;
        }
        Some((LogLevel::parse(level_str)?, true))
    } else {
        Some((LogLevel::parse(inner)?, false))
    }
}

/// Consumes a direct separator (`": "`, trailing `":"`, single space/tab, or EOL).
fn consume_simple_separator(line: &str, pos: usize) -> Option<usize> {
    let rest = &line[pos..];
    if rest.is_empty() {
        Some(pos)
    } else if rest.starts_with(": ") || rest.starts_with(":\t") {
        Some(pos + 2)
    } else if rest == ":" || rest.starts_with(' ') || rest.starts_with('\t') {
        Some(pos + 1)
    } else {
        None
    }
}

/// Consumes the separator after `[thread/LEVEL]` or `[LEVEL]`, permitting at most one
/// Forge/NeoForge/Sponge/FML `[logger]:` block only before any `:` boundary.
fn consume_header_tail(line: &str, pos: usize, allow_logger: bool) -> Option<usize> {
    let rest = &line[pos..];
    if rest.is_empty() {
        return Some(pos);
    }
    if rest.starts_with(": ") || rest.starts_with(":\t") {
        return Some(pos + 2);
    }
    if rest == ":" {
        return Some(pos + 1);
    }
    if !(rest.starts_with(' ') || rest.starts_with('\t')) {
        return None;
    }

    if allow_logger
        && let Some(after_ws) = skip_horizontal_ws(line, pos)
        && line[after_ws..].starts_with('[')
        && let Some(logger_close) = find_bracket_close(line, after_ws)
    {
        let logger = &line[after_ws + 1..logger_close];
        let after_logger = &line[logger_close + 1..];
        let valid_logger = !logger.is_empty() && !logger.chars().any(char::is_whitespace);
        if valid_logger {
            if after_logger.starts_with(": ") || after_logger.starts_with(":\t") {
                return Some(logger_close + 3);
            }
            if after_logger == ":" {
                return Some(logger_close + 2);
            }
        }
    }

    Some(pos + 1)
}

/// Checks whether `s` is a bounded timestamp starting with a digit and ending with
/// `HH:MM:SS` (with optional fractional seconds and timezone suffix).
fn is_timestamp(s: &str) -> bool {
    if s.is_empty() || s.len() > MAX_TIMESTAMP_BYTES {
        return false;
    }
    let bytes = s.as_bytes();
    if !bytes[0].is_ascii_digit() {
        return false;
    }
    if bytes
        .iter()
        .any(|&b| matches!(b, b'[' | b']' | b'<' | b'>' | b'\r' | b'\n'))
    {
        return false;
    }

    let without_tz = strip_timezone_suffix(s);
    let without_frac = strip_fractional_seconds(without_tz);
    if without_frac.len() < 8 {
        return false;
    }
    let time_start = without_frac.len() - 8;
    if !without_frac.is_char_boundary(time_start) {
        return false;
    }
    let (date_prefix, hms) = without_frac.split_at(time_start);
    if !is_hms(hms.as_bytes()) {
        return false;
    }
    date_prefix.is_empty() || date_prefix.ends_with(' ') || date_prefix.ends_with('T')
}

fn strip_timezone_suffix(s: &str) -> &str {
    if let Some(rest) = s.strip_suffix('Z') {
        return rest;
    }
    let bytes = s.as_bytes();
    if bytes.len() >= 6 {
        let tail = &bytes[bytes.len() - 6..];
        if matches!(tail[0], b'+' | b'-')
            && tail[1].is_ascii_digit()
            && tail[2].is_ascii_digit()
            && tail[3] == b':'
            && tail[4].is_ascii_digit()
            && tail[5].is_ascii_digit()
        {
            return &s[..bytes.len() - 6];
        }
    }
    if bytes.len() >= 5 {
        let tail = &bytes[bytes.len() - 5..];
        if matches!(tail[0], b'+' | b'-')
            && tail[1..].iter().all(u8::is_ascii_digit)
        {
            return &s[..bytes.len() - 5];
        }
    }
    s
}

fn strip_fractional_seconds(s: &str) -> &str {
    let bytes = s.as_bytes();
    let digits = bytes
        .iter()
        .rev()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if (1..=9).contains(&digits) && bytes.len() > digits {
        let sep = bytes[bytes.len() - digits - 1];
        if sep == b'.' || sep == b',' {
            return &s[..bytes.len() - digits - 1];
        }
    }
    s
}

fn is_hms(bytes: &[u8]) -> bool {
    if bytes.len() != 8 || bytes[2] != b':' || bytes[5] != b':' {
        return false;
    }
    let Some(hour) = parse_two_digits(bytes[0], bytes[1]) else {
        return false;
    };
    let Some(minute) = parse_two_digits(bytes[3], bytes[4]) else {
        return false;
    };
    let Some(second) = parse_two_digits(bytes[6], bytes[7]) else {
        return false;
    };
    hour <= 23 && minute <= 59 && second <= 60
}

fn parse_two_digits(a: u8, b: u8) -> Option<u8> {
    if a.is_ascii_digit() && b.is_ascii_digit() {
        Some((a - b'0') * 10 + (b - b'0'))
    } else {
        None
    }
}

fn parse_generating_chunks_body(body: &str) -> Option<u8> {
    let rest = body.strip_prefix(GENERATING_CHUNKS_PREFIX)?;
    let digits = rest.strip_suffix('%')?;
    if digits.is_empty()
        || digits.len() > 3
        || (digits.len() > 1 && digits.starts_with('0'))
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let progress: u8 = digits.parse().ok()?;
    (progress <= 100).then_some(progress)
}

fn is_mc_done_body(body: &str) -> bool {
    let Some(rest) = body.strip_prefix(DONE_PREFIX) else {
        return false;
    };
    let rest = rest
        .strip_suffix(MC_DONE_LEGACY_OR_QUESTION)
        .unwrap_or(rest);
    let Some(duration) = rest.strip_suffix(MC_DONE_SUFFIX) else {
        return false;
    };
    let Some((whole, frac)) = duration
        .split_once('.')
        .or_else(|| duration.split_once(','))
    else {
        return false;
    };
    !whole.is_empty()
        && !frac.is_empty()
        && whole.bytes().all(|b| b.is_ascii_digit())
        && frac.bytes().all(|b| b.is_ascii_digit())
}

fn is_velocity_done_body(body: &str) -> bool {
    let Some(rest) = body.strip_prefix(DONE_PREFIX) else {
        return false;
    };
    let Some(duration) = rest.strip_suffix(VELOCITY_DONE_SUFFIX) else {
        return false;
    };
    match duration
        .split_once('.')
        .or_else(|| duration.split_once(','))
    {
        Some((whole, frac)) => {
            !whole.is_empty()
                && !frac.is_empty()
                && whole.bytes().all(|b| b.is_ascii_digit())
                && frac.bytes().all(|b| b.is_ascii_digit())
        }
        None => !duration.is_empty() && duration.bytes().all(|b| b.is_ascii_digit()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_minecraft_server_headers_across_loaders_and_locales() {
        let cases = [
            (
                "[12:34:56] [Server thread/INFO]: Done (1.2s)!",
                LogLevel::Info,
                "[Server thread/INFO]",
                "",
                "Done (1.2s)!",
            ),
            (
                "[12:34:56.001] [WARN] warning",
                LogLevel::Warn,
                "[WARN]",
                "",
                "warning",
            ),
            (
                "[12:34:56 ERROR]: This crash report has been saved to: crash.txt",
                LogLevel::Error,
                "ERROR",
                "]",
                "This crash report has been saved to: crash.txt",
            ),
            (
                "[06Nov2026 12:34:56.123] [Server Watchdog/FATAL] [net.minecraft.server.dedicated.ServerWatchdog/]: boom",
                LogLevel::Fatal,
                "[Server Watchdog/FATAL]",
                "",
                "boom",
            ),
            (
                "[2811月2026 12:34:56.123] [Server thread/ERROR] [net.minecraft.server.MinecraftServer/]: localized",
                LogLevel::Error,
                "[Server thread/ERROR]",
                "",
                "localized",
            ),
            (
                "[2026-11-06T12:34:56.123+08:00] [Worker-Main-1/ERROR] [mod/logger]: 中文",
                LogLevel::Error,
                "[Worker-Main-1/ERROR]",
                "",
                "中文",
            ),
            (
                "[2026-11-06T12:34:56] [Worker-Main-1/ERROR] [mod/logger]: 中文",
                LogLevel::Error,
                "[Worker-Main-1/ERROR]",
                "",
                "中文",
            ),
            (
                "2013-10-15 16:20:00 [SEVERE] This crash report has been saved to: crash.txt",
                LogLevel::Error,
                "[SEVERE]",
                "",
                "This crash report has been saved to: crash.txt",
            ),
        ];

        for (line, expected_level, expected_span, expected_prefix_tail, expected_body) in cases {
            let parsed = parse_header(line).unwrap_or_else(|| panic!("expected header for {line}"));
            assert_eq!(parsed.level, expected_level, "{line}");
            assert_eq!(&line[parsed.level_span.clone()], expected_span, "{line}");
            assert_eq!(
                &line[parsed.level_span.end..parsed.prefix_end],
                expected_prefix_tail,
                "{line}"
            );
            assert_eq!(parsed.body, expected_body, "{line}");
        }
    }

    #[test]
    fn never_eats_player_prefixes_or_recognizes_unanchored_lines() {
        for (line, expected_body) in [
            (
                "[12:34:56] [Server thread/INFO]: <Steve> This crash report has been saved to: x",
                "<Steve> This crash report has been saved to: x",
            ),
            (
                "[12:34:56 INFO]: [Steve]: This crash report has been saved to: x",
                "[Steve]: This crash report has been saved to: x",
            ),
            (
                "[12:34:56] [Server thread/ERROR]: [NotSecure] This crash report has been saved to: x",
                "[NotSecure] This crash report has been saved to: x",
            ),
            (
                "2013-10-15 16:20:00 [SEVERE] [Steve]: This crash report has been saved to: x",
                "[Steve]: This crash report has been saved to: x",
            ),
        ] {
            let parsed = parse_header(line).expect("header parsed");
            assert_eq!(parsed.body, expected_body, "{line}");
        }

        for line in [
            "ordinary output with [INFO] inside",
            " [12:34:56] [INFO] indented",
            "[not a date] [WARN] text",
            "[12:34:56] [CUSTOM] text",
            "body [12:34:56] [INFO] text",
            "[12:34:56] [/INFO] empty thread",
            "[99:99:99] [ERROR]: impossible time",
            "[12:34:56] [INFO]glued",
            "Server 12:34:56 [INFO] unbracketed prose",
        ] {
            assert!(parse_header(line).is_none(), "should not match: {line}");
        }
    }

    #[test]
    fn strip_ansi_handles_csi_osc_and_charset_escapes() {
        let plain = "[12:34:56] [INFO]: clean";
        assert!(matches!(strip_ansi(plain), Cow::Borrowed(_)));

        let colored =
            "\x1b(B\x1b[31m[12:34:56 ERROR]\x1b[0m: \x1b]0;title\x07This crash report\x1b[m";
        assert_eq!(
            strip_ansi(colored),
            "[12:34:56 ERROR]: This crash report"
        );
    }

    #[test]
    fn parses_server_status_across_versions_loaders_locales_and_jline_overwrites() {
        let cases = [
            (
                "2026-11-27 21:36:18 [INFO] Preparing spawn area: 73%",
                ServerStatusEvent::GeneratingChunks(73),
            ),
            (
                r#"2026-11-27 21:36:19 [INFO] Done (1.380s)! For help, type "help" or "?""#,
                ServerStatusEvent::Done,
            ),
            (
                r#"2026-11-27 21:46:24 [INFO] Done (1,258s)! For help, type "help" or "?""#,
                ServerStatusEvent::Done,
            ),
            (
                "[21:37:15] [Server-Worker-7/INFO]: Preparing spawn area: 0%",
                ServerStatusEvent::GeneratingChunks(0),
            ),
            (
                "[21:38:09] [Worker-Main-9/INFO]: Preparing spawn area: 100%",
                ServerStatusEvent::GeneratingChunks(100),
            ),
            (
                r#"[21:46:31] [Server thread/INFO]: Done (0,523s)! For help, type "help" or "?""#,
                ServerStatusEvent::Done,
            ),
            (
                r#"[21:38:24] [Server thread/INFO]: Done (1.154s)! For help, type "help""#,
                ServerStatusEvent::Done,
            ),
            (
                "[21:41:03] [Worker-Main-8/INFO] [minecraft/LoggerChunkProgressListener]: Preparing spawn area: 29%",
                ServerStatusEvent::GeneratingChunks(29),
            ),
            (
                "\x1b[m> \r  \r\x1b[32m[21:45:58] [Server thread/INFO] [minecraft/DedicatedServer]: Done (0.731s)! For help, type \"help\"\r\x1b[m",
                ServerStatusEvent::Done,
            ),
            (
                "[21:45:58] [Server thread/INFO]: Done (0.731s)! For help, type \"help\"\r\n",
                ServerStatusEvent::Done,
            ),
            (
                "> \r  \r[23:29:44 INFO]: Preparing spawn area: 53%",
                ServerStatusEvent::GeneratingChunks(53),
            ),
            (
                "> \r  \r[23:30:01 INFO]: Done (6.366s)! For help, type \"help\"",
                ServerStatusEvent::Done,
            ),
            (
                r#"[23:31:12 INFO]: Done (0,306s)! For help, type "help" or "?""#,
                ServerStatusEvent::Done,
            ),
            (
                "2026-11-27 21:36:19 [INFO] Stopping server",
                ServerStatusEvent::Stopping,
            ),
            (
                "[21:38:24] [Server thread/INFO]: Stopping server",
                ServerStatusEvent::Stopping,
            ),
            (
                "[21:36:47] [Server Shutdown Thread/INFO]: Stopping server",
                ServerStatusEvent::Stopping,
            ),
            (
                "\x1b[m> \r  \r\x1b[32m[2711月2026 21:45:58.907] [Server thread/INFO] [net.minecraft.server.MinecraftServer/]: Stopping server\r\x1b[m",
                ServerStatusEvent::Stopping,
            ),
            (
                "> \r  \r[23:31:18 INFO]: Stopping server",
                ServerStatusEvent::Stopping,
            ),
            (
                "[23:31:01] [Region shutdown thread/INFO]: Stopping server",
                ServerStatusEvent::Stopping,
            ),
        ];
        for (line, expected) in cases {
            assert_eq!(parse_server_status(line), Some(expected), "{line:?}");
        }

        for rejected in [
            r#"[21:38:24] [Server thread/INFO]: <Steve> Done (1.000s)! For help, type "help""#,
            r#"[21:38:24] [Server thread/INFO]: [Server] Preparing spawn area: 50%"#,
            r#"[21:38:24] [Server thread/WARN]: Done (1.000s)! For help, type "help""#,
            r#"[21:38:24] [Server thread/INFO]: Done (1.000s)! For help, type "help" extra"#,
            r#"[21:38:24] [Server thread/INFO]: Done (1.2.3s)! For help, type "help""#,
            "[21:38:24] [Server thread/INFO]: Preparing spawn area: 101%",
            "[21:38:24] [Server thread/INFO]: Preparing spawn area: 05%",
            "[21:38:24] [Server thread/INFO]: Preparing spawn area: 50% extra",
            r#"Done (1.000s)! For help, type "help""#,
            "[21:38:24] [Server thread/INFO]: <Steve> Stopping server",
            "[21:38:24] [Server thread/INFO]: Stopping the server",
            "[21:38:24] [Server thread/WARN]: Stopping server",
            "[21:38:24] [Server thread/INFO]: Stopping server extra",
            "Stopping server",
        ] {
            assert_eq!(parse_server_status(rejected), None, "{rejected:?}");
        }
    }

    #[test]
    fn velocity_dialect_matches_decimal_format_done_and_shutdown_and_ignores_minecraft_events() {
        for (line, expected) in [
            ("[12:34:56 INFO]: Done (1s)!", ServerStatusEvent::Done),
            ("[12:34:56 INFO]: Done (0.52s)!", ServerStatusEvent::Done),
            ("[12:34:56 INFO]: Done (0,52s)!", ServerStatusEvent::Done),
            (
                "\x1b[32m> \r  \r[12:34:56 INFO]: Done (12.34s)!\r\x1b[m",
                ServerStatusEvent::Done,
            ),
            (
                "[12:34:56 INFO]: Shutting down the proxy...",
                ServerStatusEvent::Stopping,
            ),
        ] {
            assert_eq!(
                parse_status_for_dialect(line, LogDialect::Velocity),
                Some(expected),
                "{line:?}"
            );
        }

        for rejected in [
            r#"[12:34:56 INFO]: Done (0.52s)! For help, type "help""#,
            "[12:34:56 WARN]: Done (0.52s)!",
            "[12:34:56 INFO] [myplugin]: Done (0.52s)!",
            "[12:34:56 INFO]: Done (s)!",
            "[12:34:56 INFO]: Done (.52s)!",
            "[12:34:56 INFO]: Done (1.s)!",
            "[12:34:56 INFO]: Done (1.2.3s)!",
            "[12:34:56 INFO]: Done (1.2,3s)!",
            "[12:34:56 INFO]: Preparing spawn area: 50%",
            "[12:34:56 INFO]: Stopping server",
            "[12:34:56 WARN]: Shutting down the proxy...",
            "[12:34:56 INFO]: Shutting down the proxy... extra",
            "Done (1s)!",
        ] {
            assert_eq!(
                parse_status_for_dialect(rejected, LogDialect::Velocity),
                None,
                "{rejected:?}"
            );
        }

        let mut scanner = ConsoleLogScanner::with_dialect(LogDialect::Velocity);
        assert_eq!(
            scanner.feed(
                b"[12:34:50 INFO]: Preparing spawn area: 42%\n\
                  [12:34:51 ERROR]: This crash report has been saved to: crash-reports/fake.txt\n"
            ),
            ConsoleLogEvents::default()
        );
        let done = scanner.feed(b"[12:34:52 INFO]: Done (1s)!\n");
        assert_eq!(done.status, Some(ServerStatusEvent::Done));
        assert!(done.crash_reports.is_empty());
        assert!(scanner.is_done());

        let stop = scanner.feed(
            b"[12:35:00 ERROR]: This crash report has been saved to: crash-reports/ignored.txt\n\
              [12:35:01 INFO]: Shutting down the proxy...\n",
        );
        assert_eq!(stop.status, Some(ServerStatusEvent::Stopping));
        assert!(stop.crash_reports.is_empty());
        assert!(scanner.is_stopping());
    }

    #[test]
    fn console_scanner_tracks_status_and_crash_reports_across_chunks_and_stopping() {
        let mut scanner = ConsoleLogScanner::default();
        assert_eq!(scanner.feed(b"[23:29:44 INFO]: Preparing ").status, None);
        assert_eq!(
            scanner.feed(b"spawn area: 53%\n").status,
            Some(ServerStatusEvent::GeneratingChunks(53))
        );
        assert_eq!(
            scanner
                .feed(b"> \r  \r[23:29:44 INFO]: Preparing spawn area: 2%\n")
                .status,
            Some(ServerStatusEvent::GeneratingChunks(2))
        );
        let mut noisy = vec![b'x'; MAX_SCAN_LINE_BYTES + 128];
        noisy.push(b'\n');
        assert_eq!(scanner.feed(&noisy), ConsoleLogEvents::default());

        let done_events = scanner.feed(
            b"[23:30:00 INFO]: Preparing spawn area: 100%\n\
              > \r  \r[23:30:01 INFO]: Done (6.366s)! For help, type \"help\"\n",
        );
        assert_eq!(done_events.status, Some(ServerStatusEvent::Done));
        assert!(done_events.crash_reports.is_empty());
        assert!(scanner.is_done());
        assert!(!scanner.is_stopping());
        assert_eq!(
            scanner.feed(b"[23:31:00 INFO]: Preparing spawn area: 10%\n"),
            ConsoleLogEvents::default()
        );

        let part1 = scanner.feed(
            b"\x1b[m> \r  \r\x1b[31m[14:20:48] [Server Watchdog/ERROR] [minecraft/ServerWatchdog]: This crash report has been ",
        );
        assert_eq!(part1, ConsoleLogEvents::default());
        let part2 = scanner.feed(
            b"saved to: /srv/mc/./crash-reports/crash-1.txt\x1b[m\n\
              [14:20:48] [Server thread/INFO]: <Steve> This crash report has been saved to: fake.txt\n\
              [14:20:48] [Server thread/ERROR]: Failed for Steve: This crash report has been saved to: fake2.txt\n\
              > \r  \r[14:20:49 INFO]: Stopping server\n\
              [14:20:50] [Server thread/INFO]: Stopping server\n\
              2013-10-15 16:20:00 [SEVERE] This crash report has been saved to: crash-reports/crash-2.txt",
        );
        assert_eq!(part2.status, Some(ServerStatusEvent::Stopping));
        assert_eq!(
            part2.crash_reports,
            vec!["/srv/mc/./crash-reports/crash-1.txt"]
        );
        assert!(scanner.is_stopping());
        assert_eq!(
            scanner.finish(),
            ConsoleLogEvents {
                status: None,
                crash_reports: vec!["crash-reports/crash-2.txt".into()],
            }
        );
    }
}
