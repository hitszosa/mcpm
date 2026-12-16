//! Pure ISO-8859-1 Java `.properties` lexer, lazy selective decoder, and byte-preserving
//! `upsert_key` / `remove_key` lossless editor.

// Imports

use std::{
    borrow::Cow,
    collections::HashMap,
    fs::File,
    io::{self, BufRead, BufReader, Cursor, Write},
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};

/// Selected raw values are decoded lazily, so disabled features do not validate unused settings.
///
/// # Implementations
/// - [`Self::read_selected`], [`Self::read`], [`Self::get`]: generic key decoding in this module.
/// - [`Self::server_port`], [`Self::rcon`]: Minecraft port and RCON projections in `super::rcon`.
pub struct Properties {
    values: HashMap<String, Value>,
}

enum Value {
    Raw { bytes: Vec<u8>, line: usize },
    Decoded(String),
}

impl Properties {
    pub fn read_selected(path: &Path, keys: &[&str]) -> Result<Option<Self>> {
        Self::read_file(path, Some(keys))
    }

    /// Parses every key and value, allowing callers to distinguish a malformed document
    /// from invalid typed settings. Selected reads retain their existing lazy semantics.
    pub fn read(path: &Path) -> Result<Option<Self>> {
        Self::read_file(path, None)
    }

    pub fn get(&self, key: &str) -> Result<Option<String>> {
        Ok(self.value(key)?.map(Cow::into_owned))
    }

    pub(super) fn value(&self, key: &str) -> Result<Option<Cow<'_, str>>> {
        self.values
            .get(key)
            .map(|value| match value {
                Value::Decoded(value) => Ok(Cow::Borrowed(value.as_str())),
                Value::Raw { bytes, line } => decode(bytes)
                    .map(Cow::Owned)
                    .with_context(|| format!("invalid properties value for {key} at line {line}")),
            })
            .transpose()
    }

    fn read_file(path: &Path, keys: Option<&[&str]>) -> Result<Option<Self>> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(error).with_context(|| format!("failed to read properties {path:?}"));
            }
        };
        let mut reader = BufReader::new(file);
        read_reader(&mut reader, keys).map(Some)
    }
}

/// Decodes all Java Properties entries from an ISO-8859-1 byte slice (last declaration wins).
pub fn parse_bytes(bytes: &[u8]) -> Result<HashMap<String, String>> {
    Ok(parse_document(bytes)?
        .values
        .into_iter()
        .map(|(key, value)| match value {
            Value::Decoded(decoded) => (key, decoded),
            Value::Raw { .. } => unreachable!("full parse eagerly decodes every value"),
        })
        .collect())
}

/// Decodes all Java Properties entries in declaration order (last declaration wins for duplicate
/// keys, preserving first-seen slot order).
pub fn parse_ordered(bytes: &[u8]) -> Result<Vec<(String, String)>> {
    let mut lines = LogicalLines::new(Cursor::new(bytes));
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut positions: HashMap<String, usize> = HashMap::new();
    while let Some(line) = lines.next()? {
        let Some((key, value)) = decode_logical_entry(line.content, line.number, None)? else {
            continue;
        };
        let Value::Decoded(value) = value else {
            unreachable!("full decode always yields Value::Decoded");
        };
        if let Some(&idx) = positions.get(&key) {
            entries[idx].1 = value;
        } else {
            let idx = entries.len();
            positions.insert(key.clone(), idx);
            entries.push((key, value));
        }
    }
    Ok(entries)
}

/// Inserts or updates `key` in a Java Properties document while preserving comments,
/// blank lines, unrelated logical lines, and original line endings byte-for-byte.
///
/// If `key` appears multiple times, earlier declarations are dropped and the last
/// occurrence is replaced so Java's last-wins semantics remain unambiguous.
pub fn upsert_key(existing: Option<&[u8]>, key: &str, value: &str) -> Result<Vec<u8>> {
    let Some(bytes) = existing else {
        let mut output = Vec::new();
        encode_entry(&mut output, key, value, b"\n");
        return Ok(output);
    };

    let mut lines = LogicalLines::new(Cursor::new(bytes));
    let mut matches = Vec::new();
    let mut continuing = false;
    while let Some(line) = lines.next()? {
        continuing = line.continued_at_eof;
        if logical_key_matches(line.content, key) {
            matches.push((line.start, line.end, line.eol));
        }
    }
    let default_eol = lines.first_eol.unwrap_or(b"\n");

    let mut output = Vec::with_capacity(bytes.len() + key.len() + value.len() + 4);
    if let Some((&(last_start, last_end, last_eol), earlier)) = matches.split_last() {
        let mut emitted = 0;
        for &(start, end, _) in earlier {
            output.extend_from_slice(&bytes[emitted..start]);
            emitted = end;
        }
        output.extend_from_slice(&bytes[emitted..last_start]);
        let eol = if !last_eol.is_empty() {
            last_eol
        } else {
            default_eol
        };
        encode_entry(&mut output, key, value, eol);
        output.extend_from_slice(&bytes[last_end..]);
    } else {
        output.extend_from_slice(bytes);
        if !bytes.is_empty() && !matches!(bytes.last(), Some(b'\n' | b'\r')) {
            output.extend_from_slice(default_eol);
        }
        if continuing {
            if bytes.ends_with(b"\r") && default_eol == b"\n" {
                output.push(b'\r');
            } else {
                output.extend_from_slice(default_eol);
            }
        }
        encode_entry(&mut output, key, value, default_eol);
    }

    Ok(output)
}

/// Removes all declarations of `key` from a Java Properties document without decoding unrelated
/// values, preserving comments, blank lines, continuations, and original line endings byte-for-byte.
///
/// Returns `(updated_bytes, removed)`.
pub fn remove_key(existing: &[u8], key: &str) -> Result<(Vec<u8>, bool)> {
    let mut lines = LogicalLines::new(Cursor::new(existing));
    let mut matches = Vec::new();
    while let Some(line) = lines.next()? {
        if logical_key_matches(line.content, key) {
            matches.push((line.start, line.end));
        }
    }
    if matches.is_empty() {
        return Ok((existing.to_vec(), false));
    }
    let mut output = Vec::with_capacity(existing.len());
    let mut emitted = 0usize;
    for (start, end) in matches {
        output.extend_from_slice(&existing[emitted..start]);
        emitted = end;
    }
    output.extend_from_slice(&existing[emitted..]);
    Ok((output, true))
}

pub(super) fn parse_document(bytes: &[u8]) -> Result<Properties> {
    read_reader(&mut Cursor::new(bytes), None)
}

pub(super) fn read_reader(reader: &mut impl BufRead, keys: Option<&[&str]>) -> Result<Properties> {
    let mut lines = LogicalLines::new(reader);
    let mut values = HashMap::new();
    while let Some(line) = lines.next()? {
        if let Some((key, value)) = decode_logical_entry(line.content, line.number, keys)? {
            values.insert(key, value);
        }
    }
    Ok(Properties { values })
}

/// Lazily decodes only `key` from `bytes` without touching unrelated lines.
/// Returns `(decoded_value, key_was_present, decode_failed)`.
pub(super) fn inspect_single_property_lazy(
    bytes: Option<&[u8]>,
    key: &str,
) -> (Option<String>, bool, bool) {
    let Some(bytes) = bytes else {
        return (None, false, false);
    };
    let Ok(props) = read_reader(&mut Cursor::new(bytes), Some(&[key])) else {
        return (None, false, true);
    };
    let present = props.values.contains_key(key);
    match props.get(key) {
        Ok(val) => (val, present, false),
        Err(_) => (None, present, true),
    }
}

pub(super) fn decode_raw_bytes_lossy_latin1(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|&byte| byte as char).collect(),
    }
}

pub(super) fn value_start_after_key(line: &[u8], boundary: usize) -> usize {
    let mut value = boundary;
    while line.get(value).is_some_and(|byte| space(*byte)) {
        value += 1;
    }
    if line
        .get(value)
        .is_some_and(|byte| matches!(*byte, b'=' | b':'))
    {
        value += 1;
    }
    while line.get(value).is_some_and(|byte| space(*byte)) {
        value += 1;
    }
    value
}

/// Computes the byte offset in a raw physical span where the property value begins.
/// Returns `None` if a line continuation splits the key or separator itself.
pub(super) fn raw_key_and_separator_len(raw_span: &[u8]) -> Option<usize> {
    let mut pos = 0usize;
    while raw_span.get(pos).is_some_and(|b| space(*b)) {
        pos += 1;
    }
    let mut escaped = false;
    while let Some(&byte) = raw_span.get(pos) {
        if matches!(byte, b'\n' | b'\r') {
            return None;
        }
        if !escaped && (space(byte) || matches!(byte, b'=' | b':')) {
            break;
        }
        escaped = !escaped && byte == b'\\';
        pos += 1;
    }
    while raw_span.get(pos).is_some_and(|b| space(*b)) {
        pos += 1;
    }
    if raw_span.get(pos).is_some_and(|b| matches!(*b, b'=' | b':')) {
        pos += 1;
    }
    while raw_span.get(pos).is_some_and(|b| space(*b)) {
        pos += 1;
    }
    Some(pos)
}

pub(super) fn encode_entry(out: &mut Vec<u8>, key: &str, value: &str, eol: &[u8]) {
    encode_key(out, key);
    out.push(b'=');
    encode_value(out, value);
    out.extend_from_slice(eol);
}

pub(super) fn encode_key(out: &mut Vec<u8>, key: &str) {
    encode_component(out, key, true);
}

/// Shared logical lines with decoded boundaries and exact source spans for lossless edits.
pub(super) struct LogicalLines<R> {
    reader: R,
    logical: Vec<u8>,
    offset: usize,
    number: usize,
    first_eol: Option<&'static [u8]>,
}

impl<R: BufRead> LogicalLines<R> {
    pub(super) fn new(reader: R) -> Self {
        Self {
            reader,
            logical: Vec::new(),
            offset: 0,
            number: 0,
            first_eol: None,
        }
    }

    pub(super) fn next(&mut self) -> io::Result<Option<LogicalLine<'_>>> {
        self.logical.clear();
        let mut start = None;
        let mut last_eol: &'static [u8] = b"";
        let mut continuing = false;
        loop {
            let segment = self.logical.len();
            let Some((length, eol)) =
                physical_line(&mut self.reader, &mut self.logical, continuing)?
            else {
                break;
            };
            let line_start = self.offset;
            self.offset += length + eol.len();
            self.number += 1;
            if self.first_eol.is_none() && !eol.is_empty() {
                self.first_eol = Some(eol);
            }
            let content = &self.logical[segment..];
            if !continuing && content.is_empty() {
                continue;
            }
            start.get_or_insert((line_start, self.number));
            continuing = ends_with_continuation(content);
            if continuing {
                self.logical.pop();
            }
            last_eol = eol;
            if !continuing {
                break;
            }
        }
        Ok(start.map(|(start, number)| LogicalLine {
            content: &self.logical,
            start,
            end: self.offset,
            number,
            eol: last_eol,
            continued_at_eof: continuing,
        }))
    }
}

pub(super) struct LogicalLine<'a> {
    pub(super) content: &'a [u8],
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) number: usize,
    pub(super) eol: &'static [u8],
    pub(super) continued_at_eof: bool,
}

pub(super) fn key_boundary(line: &[u8]) -> usize {
    let mut escaped = false;
    for (index, byte) in line.iter().copied().enumerate() {
        if !escaped && (space(byte) || matches!(byte, b'=' | b':')) {
            return index;
        }
        escaped = !escaped && byte == b'\\';
    }
    line.len()
}

pub(super) fn decode_key(raw_key: &[u8]) -> Result<Cow<'_, str>> {
    if raw_key.is_ascii() && !raw_key.contains(&b'\\') {
        Ok(Cow::Borrowed(
            std::str::from_utf8(raw_key).expect("ASCII key"),
        ))
    } else {
        decode(raw_key).map(Cow::Owned)
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<String> {
    let mut output = String::with_capacity(bytes.len());
    let mut position = 0;
    while let Some(&byte) = bytes.get(position) {
        position += 1;
        if byte != b'\\' {
            output.push(byte as char);
            continue;
        }
        let Some(&escape) = bytes.get(position) else {
            break;
        };
        position += 1;
        match escape {
            b't' => output.push('\t'),
            b'n' => output.push('\n'),
            b'r' => output.push('\r'),
            b'f' => output.push('\u{c}'),
            b'u' => {
                let high = unit(bytes, &mut position)?;
                let code = if (0xd800..=0xdbff).contains(&high) {
                    if bytes.get(position..position + 2) != Some(b"\\u") {
                        bail!("unpaired Unicode surrogate");
                    }
                    position += 2;
                    let low = unit(bytes, &mut position)?;
                    ensure!(
                        (0xdc00..=0xdfff).contains(&low),
                        "unpaired Unicode surrogate"
                    );
                    0x10000 + (((high as u32 - 0xd800) << 10) | (low as u32 - 0xdc00))
                } else {
                    high as u32
                };
                output.push(char::from_u32(code).context("unpaired Unicode surrogate")?);
            }
            other => output.push(other as char),
        }
    }
    Ok(output)
}

fn encode_value(out: &mut Vec<u8>, value: &str) {
    encode_component(out, value, false);
}

fn encode_component(out: &mut Vec<u8>, text: &str, is_key: bool) {
    let mut leading_space = true;
    for ch in text.chars() {
        if ch != ' ' {
            leading_space = false;
        }
        match ch {
            '\\' => out.extend_from_slice(b"\\\\"),
            '\n' => out.extend_from_slice(b"\\n"),
            '\r' => out.extend_from_slice(b"\\r"),
            '\t' => out.extend_from_slice(b"\\t"),
            '\u{c}' => out.extend_from_slice(b"\\f"),
            ' ' if is_key || leading_space => out.extend_from_slice(b"\\ "),
            '=' | ':' | '#' | '!' if is_key => {
                out.push(b'\\');
                out.push(ch as u8);
            }
            ch if ch.is_ascii() && !ch.is_control() => out.push(ch as u8),
            ch => {
                for unit in ch.encode_utf16(&mut [0; 2]) {
                    let _ = write!(out, "\\u{unit:04X}");
                }
            }
        }
    }
}

fn space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | 0x0c)
}

fn trim_leading_space(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|byte| !space(*byte))
        .unwrap_or(bytes.len());
    &bytes[start..]
}

fn ends_with_continuation(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .rev()
        .take_while(|byte| **byte == b'\\')
        .count()
        % 2
        == 1
}

/// Appends only the meaningful bytes of one physical line. Counts skipped bytes for edit spans.
fn physical_line(
    reader: &mut impl BufRead,
    logical: &mut Vec<u8>,
    continuing: bool,
) -> io::Result<Option<(usize, &'static [u8])>> {
    let mut length = 0;
    let mut leading = true;
    let mut comment = false;
    loop {
        let bytes = reader.fill_buf()?;
        if bytes.is_empty() {
            return Ok((length != 0).then_some((length, &b""[..])));
        }
        let newline = bytes.iter().position(|byte| matches!(*byte, b'\n' | b'\r'));
        let end = newline.unwrap_or(bytes.len());
        length += end;
        if !comment {
            let content = &bytes[..end];
            let content = if leading {
                trim_leading_space(content)
            } else {
                content
            };
            if let Some(&first) = content.first() {
                comment = leading && !continuing && matches!(first, b'#' | b'!');
                leading = false;
                if !comment {
                    logical.extend_from_slice(content);
                }
            }
        }
        if newline.is_some() {
            let cr = bytes[end] == b'\r';
            reader.consume(end + 1);
            let eol: &[u8] = if !cr {
                b"\n"
            } else if reader.fill_buf()?.first() == Some(&b'\n') {
                reader.consume(1);
                b"\r\n"
            } else {
                b"\r"
            };
            return Ok(Some((length, eol)));
        }
        reader.consume(end);
    }
}

fn logical_key_matches(logical: &[u8], target: &str) -> bool {
    let raw_key = &logical[..key_boundary(logical)];
    decode_key(raw_key).is_ok_and(|decoded| decoded.as_ref() == target)
}

fn decode_logical_entry(
    line: &[u8],
    number: usize,
    keys: Option<&[&str]>,
) -> Result<Option<(String, Value)>> {
    let boundary = key_boundary(line);
    let raw_key = &line[..boundary];
    let key = match decode_key(raw_key) {
        Ok(key) => key,
        Err(_) if keys.is_some() => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("invalid Java property at line {number}"));
        }
    };
    if keys.is_some_and(|keys| !keys.contains(&key.as_ref())) {
        return Ok(None);
    }
    let value_start = value_start_after_key(line, boundary);
    let value = if keys.is_none() {
        Value::Decoded(
            decode(&line[value_start..])
                .with_context(|| format!("invalid Java property at line {number}"))?,
        )
    } else {
        Value::Raw {
            bytes: line[value_start..].to_vec(),
            line: number,
        }
    };
    Ok(Some((key.into_owned(), value)))
}

fn unit(bytes: &[u8], position: &mut usize) -> Result<u16> {
    let digits = bytes
        .get(*position..*position + 4)
        .context("incomplete Unicode escape")?;
    let mut value = 0;
    for digit in digits {
        let digit = (*digit as char)
            .to_digit(16)
            .context("non-hexadecimal Unicode escape")?;
        value = (value << 4) | digit as u16;
    }
    *position += 4;
    Ok(value)
}
