//! Shared TSV column arguments, escaping, and row/header writers ensuring one-line records with
//! stable column counts.

use std::{
    borrow::Cow,
    io::{self, Write},
};

use clap::{Args, ValueEnum};

use super::OUTPUT_OPTIONS_HEADING;

/// Column enum contract for reusable TSV header and column-selection arguments.
pub(crate) trait TsvColumn: Copy + Eq + ValueEnum + Send + Sync + 'static {
    /// All supported columns in canonical output order.
    const ALL: &'static [Self];

    /// Column header name emitted when `-H`/`--headers` is enabled.
    fn name(self) -> &'static str;
}

/// Renders a single tabular output data model as escaped TSV rows with typed column selection.
pub(crate) trait ToTsv {
    type Column: TsvColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()>;
}

/// Reusable `-H`/`--headers` flag grouped under [`OUTPUT_OPTIONS_HEADING`].
#[derive(Args, Debug, Clone, Copy, Default)]
pub(crate) struct TsvHeaderArgs {
    /// Include column names in TSV output; ignored by TUI, Console, and JSON.
    #[arg(short = 'H', long, help_heading = OUTPUT_OPTIONS_HEADING)]
    pub(crate) headers: bool,
}

/// Reusable `--columns` / `--column` selectors grouped under [`OUTPUT_OPTIONS_HEADING`].
#[derive(Args, Debug, Clone)]
pub(crate) struct TsvColumnsArgs<C: TsvColumn> {
    /// Select comma-separated TSV columns, combined with `--column`.
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        value_name = "COLUMNS",
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    pub(crate) columns: Vec<C>,
    /// Select one TSV column; repeat to select more.
    #[arg(
        long,
        value_enum,
        value_name = "COLUMN",
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    pub(crate) column: Vec<C>,
}

impl<C: TsvColumn> Default for TsvColumnsArgs<C> {
    fn default() -> Self {
        Self {
            columns: Vec::new(),
            column: Vec::new(),
        }
    }
}

impl<C: TsvColumn> TsvColumnsArgs<C> {
    /// Whether any column selection flag was explicitly provided.
    pub(crate) fn is_explicit(&self) -> bool {
        !self.columns.is_empty() || !self.column.is_empty()
    }

    /// Returns `defaults` when no column was specified, otherwise filters `C::ALL` in canonical order.
    pub(crate) fn selected(&self, defaults: &[C]) -> Vec<C> {
        if !self.is_explicit() {
            return defaults.to_vec();
        }
        C::ALL
            .iter()
            .copied()
            .filter(|col| self.columns.contains(col) || self.column.contains(col))
            .collect()
    }
}

/// Reusable TSV header and column selection flags grouped under [`OUTPUT_OPTIONS_HEADING`].
#[derive(Args, Debug, Clone)]
pub(crate) struct TsvArgs<C: TsvColumn> {
    #[command(flatten)]
    pub(crate) header: TsvHeaderArgs,
    #[command(flatten)]
    pub(crate) columns: TsvColumnsArgs<C>,
}

impl<C: TsvColumn> Default for TsvArgs<C> {
    fn default() -> Self {
        Self {
            header: TsvHeaderArgs::default(),
            columns: TsvColumnsArgs::default(),
        }
    }
}

impl<C: TsvColumn> TsvArgs<C> {
    /// Whether `-H`/`--headers` was passed.
    pub(crate) fn headers(&self) -> bool {
        self.header.headers
    }

    /// Whether any column selection flag was explicitly provided.
    pub(crate) fn is_explicit(&self) -> bool {
        self.columns.is_explicit()
    }

    /// Returns `defaults` when no column was specified, otherwise filters `C::ALL` in canonical order.
    pub(crate) fn selected(&self, defaults: &[C]) -> Vec<C> {
        self.columns.selected(defaults)
    }
}

/// Escapes `\\`, `\t`, `\n`, and `\r` into literal two-character sequences so every TSV field
/// stays single-line and unambiguous.
pub(crate) fn escape(value: &str) -> Cow<'_, str> {
    if !value
        .bytes()
        .any(|byte| matches!(byte, b'\\' | b'\t' | b'\n' | b'\r'))
    {
        return Cow::Borrowed(value);
    }
    let mut escaped = String::with_capacity(value.len() + 4);
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '\t' => escaped.push_str("\\t"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            other => escaped.push(other),
        }
    }
    Cow::Owned(escaped)
}

/// Writes one tab-separated record followed by `\n`, escaping every field with [`escape`].
pub(crate) fn write_row<W: Write, S: AsRef<str>>(
    output: &mut W,
    fields: impl IntoIterator<Item = S>,
) -> io::Result<()> {
    let mut iter = fields.into_iter();
    if let Some(first) = iter.next() {
        output.write_all(escape(first.as_ref()).as_bytes())?;
        for field in iter {
            output.write_all(b"\t")?;
            output.write_all(escape(field.as_ref()).as_bytes())?;
        }
    }
    output.write_all(b"\n")
}

/// Writes a TSV header row only when `enabled` (`-H`/`--headers`) is true.
pub(crate) fn write_header<W: Write, S: AsRef<str>>(
    output: &mut W,
    enabled: bool,
    columns: impl IntoIterator<Item = S>,
) -> io::Result<()> {
    if enabled {
        write_row(output, columns)?;
    }
    Ok(())
}

/// Writes the TSV header row for typed `columns` when `enabled` (`-H`/`--headers`) is true.
pub(crate) fn write_columns_header<W: Write, C: TsvColumn>(
    output: &mut W,
    enabled: bool,
    columns: &[C],
) -> io::Result<()> {
    write_header(output, enabled, columns.iter().map(|column| column.name()))
}

/// Writes one TSV data row projecting typed `columns` through `value`, escaping each field.
pub(crate) fn write_columns_row<W: Write, C: TsvColumn, S: AsRef<str>>(
    output: &mut W,
    columns: &[C],
    mut value: impl FnMut(C) -> S,
) -> io::Result<()> {
    write_row(output, columns.iter().copied().map(&mut value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
    enum SampleCol {
        Key,
        Value,
        Source,
    }

    impl TsvColumn for SampleCol {
        const ALL: &'static [Self] = &[Self::Key, Self::Value, Self::Source];
        fn name(self) -> &'static str {
            match self {
                Self::Key => "key",
                Self::Value => "value",
                Self::Source => "source",
            }
        }
    }

    #[test]
    fn escape_and_typed_writers_handle_special_chars_and_zero_row_headers() {
        assert!(matches!(escape("plain-value"), Cow::Borrowed("plain-value")));
        assert_eq!(escape("a\tb\nc\rd\\e"), r"a\tb\nc\rd\\e");

        let mut buf = Vec::new();
        write_row(&mut buf, ["col\t1", "line1\r\nline2", r"C:\server\mods"]).unwrap();
        let line = String::from_utf8(buf).unwrap();
        assert_eq!(line.matches('\n').count(), 1);
        let fields: Vec<_> = line.trim_end_matches('\n').split('\t').collect();
        assert_eq!(
            fields,
            vec![r"col\t1", r"line1\r\nline2", r"C:\\server\\mods"]
        );

        // Header + row
        let mut out = Vec::new();
        write_columns_header(&mut out, true, &[SampleCol::Key, SampleCol::Value]).unwrap();
        write_columns_row(&mut out, &[SampleCol::Key, SampleCol::Value], |col| match col {
            SampleCol::Key => "x\ty",
            SampleCol::Value => "z",
            SampleCol::Source => unreachable!(),
        })
        .unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "key\tvalue\nx\\ty\tz\n");

        // Zero rows with -H still emits header line; without -H emits empty output.
        let mut header_only = Vec::new();
        write_columns_header(&mut header_only, true, &[SampleCol::Key, SampleCol::Source]).unwrap();
        assert_eq!(String::from_utf8(header_only).unwrap(), "key\tsource\n");

        let mut disabled = Vec::new();
        write_columns_header(&mut disabled, false, &[SampleCol::Key, SampleCol::Source]).unwrap();
        assert!(disabled.is_empty());
    }

    #[test]
    fn tsv_args_parses_headers_columns_and_preserves_canonical_order_under_output_heading() {
        use clap::{CommandFactory, Parser};

        #[derive(Parser)]
        struct SampleCli {
            #[command(flatten)]
            tsv: TsvArgs<SampleCol>,
        }

        let cmd = SampleCli::command();
        cmd.clone().debug_assert();
        for id in ["headers", "columns", "column"] {
            let arg = cmd.get_arguments().find(|arg| arg.get_id() == id).unwrap();
            assert_eq!(arg.get_help_heading(), Some(OUTPUT_OPTIONS_HEADING));
        }

        let default_parsed = SampleCli::try_parse_from(["sample"]).unwrap();
        assert!(!default_parsed.tsv.headers());
        assert!(!default_parsed.tsv.is_explicit());
        assert_eq!(
            default_parsed
                .tsv
                .selected(&[SampleCol::Key, SampleCol::Value]),
            vec![SampleCol::Key, SampleCol::Value]
        );

        let custom = SampleCli::try_parse_from([
            "sample",
            "-H",
            "--columns",
            "source,key",
            "--column",
            "source",
        ])
        .unwrap();
        assert!(custom.tsv.headers());
        assert!(custom.tsv.is_explicit());
        assert_eq!(
            custom.tsv.selected(SampleCol::ALL),
            vec![SampleCol::Key, SampleCol::Source]
        );
    }
}
