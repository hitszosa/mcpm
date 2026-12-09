//! Shared output contract (`TUI`, `Console`, `TSV`, `JSON`) for standalone and server-scoped `mods list`.

use std::io::{self, Write};

use clap::{Args, ValueEnum};
use kacco::operations::mods::loading::scan::CacheSummary;
use kacco_lib::local::mcmod::ModStatus;
use owo_colors::Style;
use textwrap::{Options, WordSeparator, WordSplitter, WrapAlgorithm};
use unicode_width::UnicodeWidthStr;

use crate::{
    display::{
        console::ConsoleWriter,
        styled::{StyledSegment, Tone},
    },
    output::{
        ConsoleMode, ModeSpec, OUTPUT_OPTIONS_HEADING, ToConsole, ToJson, ToTsv, TsvColumn,
        stdout_color_enabled,
        tsv::{write_columns_header, write_columns_row},
    },
    theme,
};

use super::scan::{write_cache_summary, write_loader_filtered};

/// Supported output modes for `mods list` (`TUI` on TTY, `TSV` on non-TTY, plus `Console` and `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::tui_table();

/// Selectable columns for `mods list` (7 total; 6 default excluding `status`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum ListColumn {
    Index,
    Name,
    Modid,
    Version,
    Filename,
    Status,
    Loaders,
}

impl ListColumn {
    pub(crate) const ALL: [Self; 7] = [
        Self::Index,
        Self::Name,
        Self::Modid,
        Self::Version,
        Self::Filename,
        Self::Status,
        Self::Loaders,
    ];

    pub(crate) const COUNT: usize = Self::ALL.len();

    pub(crate) const DEFAULT: [Self; 6] = [
        Self::Index,
        Self::Name,
        Self::Modid,
        Self::Version,
        Self::Filename,
        Self::Loaders,
    ];

    pub(crate) fn position(self) -> usize {
        self as usize
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Index => "Index",
            Self::Name => "Name",
            Self::Modid => "Mod ID",
            Self::Version => "Version",
            Self::Filename => "File",
            Self::Status => "Status",
            Self::Loaders => "Loaders",
        }
    }

    pub(crate) fn raw_header(self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::Name => "name",
            Self::Modid => "modid",
            Self::Version => "version",
            Self::Filename => "filename",
            Self::Status => "status",
            Self::Loaders => "loaders",
        }
    }

    fn letter(self) -> char {
        match self {
            Self::Index => 'I',
            Self::Name => 'N',
            Self::Modid => 'M',
            Self::Version => 'V',
            Self::Filename => 'F',
            Self::Status => 'S',
            Self::Loaders => 'L',
        }
    }

    fn stacked_label(self) -> &'static str {
        match self {
            Self::Index => "",
            Self::Name => "name: ",
            Self::Modid => "modid: ",
            Self::Version => "version: ",
            Self::Filename => "filename: ",
            Self::Status => "status: ",
            Self::Loaders => "loaders: ",
        }
    }
}

impl TsvColumn for ListColumn {
    const ALL: &'static [Self] = &Self::ALL;

    fn name(self) -> &'static str {
        self.raw_header()
    }
}

/// Column selection flags for `mods list` (`-C <INMVFSL>`, `--columns`, `--column`).
#[derive(Args, Debug)]
pub(crate) struct ListColumnArgs {
    /// Select columns by letters: I=index, N=name, M=modid, V=version, F=filename, S=status, L=loaders.
    #[arg(
        short = 'C',
        value_name = "INMVFSL",
        value_parser = parse_letters,
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    compact: Vec<String>,
    /// Select comma-separated columns, combined with -C and --column.
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        value_name = "COLUMNS",
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    columns: Vec<ListColumn>,
    /// Select one column; repeat to select multiple columns.
    #[arg(
        long,
        value_enum,
        value_name = "COLUMN",
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    column: Vec<ListColumn>,
}

impl ListColumnArgs {
    pub(crate) fn selected(&self) -> Vec<ListColumn> {
        let default = self.compact.is_empty() && self.columns.is_empty() && self.column.is_empty();
        if default {
            return ListColumn::DEFAULT.to_vec();
        }
        ListColumn::ALL
            .into_iter()
            .filter(|column| {
                self.columns.contains(column)
                    || self.column.contains(column)
                    || self
                        .compact
                        .iter()
                        .any(|letters| letters.contains(column.letter()))
            })
            .collect()
    }
}

fn parse_letters(value: &str) -> Result<String, String> {
    if value.is_empty()
        || !value
            .chars()
            .all(|letter| ListColumn::ALL.iter().any(|column| column.letter() == letter))
    {
        return Err("expected column letters I, N, M, V, F, S, L (for example INMVFSL)".into());
    }
    Ok(value.to_owned())
}

/// Stable JSON wire specifications for `mods list --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level element of `mods list --json` array (12 fields).
        pub(crate) struct ListItem {
            index: String,
            name: String,
            modid: Option<String>,
            version: Option<String>,
            path: String,
            filename: String,
            source: [String],
            status: #[serde(rename_all = "snake_case")] enum {
                Enabled,
                Disabled,
            },
            loaders: [String],
            failed_loaders: [String],
            extra_declarations: usize,
            error: Option<String>,
        }
    }

    impl JsonOutput for ListItem {}
}

/// Structured row data backing lossless 12-field `mods list --json` projection.
#[derive(Debug, Clone)]
pub(crate) struct ListRowRecord {
    pub(crate) index: String,
    pub(crate) name: String,
    pub(crate) modid: Option<String>,
    pub(crate) version: Option<String>,
    pub(crate) path: String,
    pub(crate) filename: String,
    pub(crate) source: Vec<String>,
    pub(crate) status: ModStatus,
    pub(crate) loaders: Vec<String>,
    pub(crate) failed_loaders: Vec<String>,
    pub(crate) extra_declarations: usize,
    pub(crate) error: Option<String>,
}

impl ToJson for ListRowRecord {
    type Spec = json::ListItem;

    fn to_json(&self) -> Self::Spec {
        json::ListItem {
            index: self.index.clone(),
            name: self.name.clone(),
            modid: self.modid.clone(),
            version: self.version.clone(),
            path: self.path.clone(),
            filename: self.filename.clone(),
            source: self.source.clone(),
            status: match self.status {
                ModStatus::Enabled => json::list_item::Status::Enabled,
                ModStatus::Disabled => json::list_item::Status::Disabled,
            },
            loaders: self.loaders.clone(),
            failed_loaders: self.failed_loaders.clone(),
            extra_declarations: self.extra_declarations,
            error: self.error.clone(),
        }
    }
}

/// Non-interactive renderable row combining styled Console cells, raw TSV cells, and structured JSON data.
#[derive(Debug)]
pub(crate) struct ListRow {
    pub(crate) cells: [Vec<StyledSegment>; ListColumn::COUNT],
    pub(crate) raw: [String; ListColumn::COUNT],
    pub(crate) name_indent: usize,
    pub(crate) record: ListRowRecord,
}

impl ListRow {
    pub(crate) fn raw_cell(&self, column: ListColumn) -> &str {
        &self.raw[column.position()]
    }

    fn width(&self, column: ListColumn) -> usize {
        self.cells[column.position()]
            .iter()
            .map(|piece| piece.text.as_str())
            .collect::<String>()
            .width()
            + self.indentation(column)
    }

    fn indentation(&self, column: ListColumn) -> usize {
        if column == ListColumn::Name {
            self.name_indent
        } else {
            0
        }
    }
}

/// Unified non-interactive output model for `mods list` (`Console`, `TSV`, `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) rows: &'a [ListRow],
    pub(crate) columns: &'a [ListColumn],
    pub(crate) width: Option<usize>,
    pub(crate) ignored: usize,
    pub(crate) ignored_filenames: &'a [String],
    pub(crate) cache: Option<CacheSummary>,
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Interactive => {
                let width = self.width.unwrap_or_else(textwrap::termwidth);
                let color = stdout_color_enabled();
                write_width_layout(out, self.rows, self.columns, width, color)?;
                write_console_summaries(
                    out,
                    self.ignored,
                    self.ignored_filenames,
                    self.cache,
                    mode,
                )
            }
            ConsoleMode::Plain => {
                if let Some(width) = self.width {
                    write_width_layout(out, self.rows, self.columns, width, false)?;
                } else {
                    for (index, row) in self.rows.iter().enumerate() {
                        if index > 0 {
                            writeln!(out)?;
                        }
                        write_plain_row(out, row, self.columns)?;
                    }
                }
                write_console_summaries(
                    out,
                    self.ignored,
                    self.ignored_filenames,
                    self.cache,
                    mode,
                )
            }
        }
    }
}

impl ToTsv for Output<'_> {
    type Column = ListColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        write_columns_header(out, headers, columns)?;
        for row in self.rows {
            write_columns_row(out, columns, |column| row.raw_cell(column))?;
        }
        Ok(())
    }
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::ListItem>;

    fn to_json(&self) -> Self::Spec {
        self.rows.iter().map(|row| row.record.to_json()).collect()
    }
}

fn write_console_summaries(
    out: &mut impl Write,
    ignored: usize,
    ignored_filenames: &[String],
    cache: Option<CacheSummary>,
    mode: ConsoleMode,
) -> io::Result<()> {
    write_loader_filtered(out, ignored, ignored_filenames, mode)?;
    if let Some(summary) = cache {
        write_cache_summary(out, summary, mode)?;
    }
    Ok(())
}

/// Unstyled, unwrapped single-column block format for `ConsoleMode::Plain` without explicit `--width`.
fn write_plain_row(
    out: &mut impl Write,
    row: &ListRow,
    columns: &[ListColumn],
) -> io::Result<()> {
    let mut console = ConsoleWriter::new(out);
    let has_index = columns.contains(&ListColumn::Index);
    if has_index {
        let index_cell = &row.cells[ListColumn::Index.position()];
        if !index_cell.iter().all(|piece| piece.text.is_empty()) {
            write_segments(&mut console, index_cell, false)?;
            writeln!(console)?;
        }
    }
    for &column in columns {
        if has_index && column == ListColumn::Index {
            continue;
        }
        let cell = &row.cells[column.position()];
        if cell.iter().all(|piece| piece.text.is_empty()) {
            continue;
        }
        let label = column.stacked_label();
        if has_index {
            let mut details = console.subwriter();
            write!(details, "{label}")?;
            write_segments(&mut details, cell, false)?;
            writeln!(details)?;
        } else {
            write!(console, "{label}")?;
            write_segments(&mut console, cell, false)?;
            writeln!(console)?;
        }
    }
    Ok(())
}

fn write_width_layout(
    output: &mut impl Write,
    rows: &[ListRow],
    columns: &[ListColumn],
    width: usize,
    color: bool,
) -> io::Result<()> {
    if let Some(widths) = allocate(rows, columns, width) {
        for row in rows {
            write_table_row(output, row, columns, &widths, color)?;
        }
    } else {
        for row in rows {
            write_stacked_row(output, row, columns, width, color)?;
        }
    }
    Ok(())
}

fn allocate(
    rows: &[ListRow],
    columns: &[ListColumn],
    width: usize,
) -> Option<[usize; ListColumn::COUNT]> {
    let mut desired = [0; ListColumn::COUNT];
    for row in rows {
        for &column in columns {
            let position = column.position();
            desired[position] = desired[position].max(row.width(column));
        }
    }
    let mut widths = [0; ListColumn::COUNT];
    for &column in columns {
        let position = column.position();
        let (minimum, maximum) = width_bounds(column, desired[ListColumn::Index.position()]);
        desired[position] = desired[position].min(maximum);
        widths[position] = desired[position].min(minimum);
    }
    let available = width.checked_sub(columns.len().saturating_sub(1) * 2)?;
    let mut used = widths.iter().sum::<usize>();
    if used > available {
        return None;
    }
    while used < available {
        let mut grew = false;
        for column in [
            ListColumn::Name,
            ListColumn::Name,
            ListColumn::Filename,
            ListColumn::Modid,
            ListColumn::Version,
            ListColumn::Loaders,
            ListColumn::Status,
        ] {
            let position = column.position();
            if used < available && columns.contains(&column) && widths[position] < desired[position]
            {
                widths[position] += 1;
                used += 1;
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    Some(widths)
}

fn width_bounds(column: ListColumn, index_width: usize) -> (usize, usize) {
    match column {
        ListColumn::Index => (index_width, index_width),
        ListColumn::Name => (8, 40),
        ListColumn::Modid => (10, 32),
        ListColumn::Version => (6, 24),
        ListColumn::Filename => (12, 48),
        ListColumn::Status => (8, 8),
        ListColumn::Loaders => (14, 40),
    }
}

fn write_table_row(
    output: &mut impl Write,
    row: &ListRow,
    columns: &[ListColumn],
    widths: &[usize; ListColumn::COUNT],
    color: bool,
) -> io::Result<()> {
    let cells: Vec<_> = columns
        .iter()
        .map(|&column| {
            wrap_cell(
                &row.cells[column.position()],
                widths[column.position()],
                column,
                row.indentation(column),
            )
        })
        .collect();
    let height = cells.iter().map(Vec::len).max().unwrap_or(1);
    for line in 0..height {
        for (position, &column) in columns.iter().enumerate() {
            let pieces = cells[position].get(line).map(Vec::as_slice).unwrap_or(&[]);
            let padding = widths[column.position()].saturating_sub(segment_width(pieces));
            write_segments(output, pieces, color)?;
            if position + 1 < columns.len() {
                write!(output, "{}", " ".repeat(padding + 2))?;
            }
        }
        writeln!(output)?;
    }
    Ok(())
}

fn write_stacked_row(
    output: &mut impl Write,
    row: &ListRow,
    columns: &[ListColumn],
    width: usize,
    color: bool,
) -> io::Result<()> {
    let mut output = ConsoleWriter::new(output);
    for &column in columns {
        let cell = &row.cells[column.position()];
        if cell.iter().all(|piece| piece.text.is_empty()) {
            continue;
        }
        if column != ListColumn::Index && width > 3 {
            let mut details = output.subwriter();
            write_stacked_cell(&mut details, row, column, width - 2, color)?;
        } else {
            write_stacked_cell(&mut output, row, column, width, color)?;
        }
    }
    writeln!(output)
}

fn write_stacked_cell(
    output: &mut ConsoleWriter<'_>,
    row: &ListRow,
    column: ListColumn,
    width: usize,
    color: bool,
) -> io::Result<()> {
    let cell = &row.cells[column.position()];
    let label = column.stacked_label();
    let minimum_content = if column == ListColumn::Loaders { 14 } else { 2 };
    if width.saturating_sub(label.len()) >= minimum_content {
        for (index, line) in wrap_cell(cell, width - label.len(), column, row.indentation(column))
            .iter()
            .enumerate()
        {
            if index == 0 {
                write!(output, "{label}")?;
            } else {
                write!(output, "{}", " ".repeat(label.len()))?;
            }
            write_segments(output, line, color)?;
            writeln!(output)?;
        }
    } else {
        for line in textwrap::wrap(label.trim_end(), width.max(1)) {
            if !line.is_empty() {
                writeln!(output, "{line}")?;
            }
        }
        for line in wrap_cell(cell, width.max(1), column, row.indentation(column)) {
            write_segments(output, &line, color)?;
            writeln!(output)?;
        }
    }
    Ok(())
}

fn wrap_cell(
    pieces: &[StyledSegment],
    width: usize,
    column: ListColumn,
    indentation: usize,
) -> Vec<Vec<StyledSegment>> {
    let indentation = indentation.min(width.saturating_sub(1));
    let text: String = pieces.iter().map(|piece| piece.text.as_str()).collect();
    let mut options = Options::new(width.saturating_sub(indentation).max(1))
        .word_splitter(WordSplitter::NoHyphenation)
        .wrap_algorithm(WrapAlgorithm::FirstFit);
    if column == ListColumn::Loaders {
        options = options.word_separator(WordSeparator::AsciiSpace);
    }
    let mut cursor = 0;
    textwrap::wrap(&text, options)
        .into_iter()
        .map(|line| {
            let start = cursor + text[cursor..].find(line.as_ref()).unwrap_or(0);
            let end = start + line.len();
            cursor = end;
            let mut offset = 0;
            let mut result = Vec::new();
            if indentation > 0 {
                result.push(StyledSegment::plain(" ".repeat(indentation)));
            }
            for piece in pieces {
                let piece_end = offset + piece.text.len();
                let slice_start = start.max(offset);
                let slice_end = end.min(piece_end);
                if slice_start < slice_end {
                    result.push(StyledSegment {
                        text: piece.text[slice_start - offset..slice_end - offset].to_owned(),
                        tone: piece.tone.clone(),
                    });
                }
                offset = piece_end;
            }
            result
        })
        .collect()
}

fn segment_width(pieces: &[StyledSegment]) -> usize {
    pieces
        .iter()
        .map(|piece| piece.text.as_str())
        .collect::<String>()
        .width()
}

fn write_segments(
    output: &mut impl Write,
    pieces: &[StyledSegment],
    color: bool,
) -> io::Result<()> {
    for piece in pieces {
        if color {
            write!(output, "{}", tone_style(&piece.tone).style(&piece.text))?;
        } else {
            write!(output, "{}", piece.text)?;
        }
    }
    Ok(())
}

fn tone_style(tone: &Tone) -> Style {
    match tone {
        Tone::Plain => Style::new(),
        Tone::Role(role) => theme::console(*role),
        Tone::Loader(id) => theme::get().loader(id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_row(
        index: &str,
        name: &str,
        modid: Option<&str>,
        version: Option<&str>,
        path: &str,
        filename: &str,
        source: Vec<String>,
        status: ModStatus,
        loaders: Vec<String>,
        failed_loaders: Vec<String>,
        extra_declarations: usize,
        error: Option<String>,
        display_loaders: &str,
    ) -> ListRow {
        let status_label = match status {
            ModStatus::Enabled => "enabled",
            ModStatus::Disabled => "disabled",
        };
        let display_filename = if source.is_empty() {
            path.to_owned()
        } else {
            format!("{path}!{}", source.join("!"))
        };
        ListRow {
            cells: [
                vec![StyledSegment::plain(format!("[{index}]"))],
                vec![StyledSegment::plain(name)],
                vec![StyledSegment::plain(modid.unwrap_or(""))],
                vec![StyledSegment::plain(version.unwrap_or(""))],
                vec![StyledSegment::plain(&display_filename)],
                vec![StyledSegment::plain(status_label)],
                vec![StyledSegment::plain(display_loaders)],
            ],
            raw: [
                index.to_owned(),
                name.to_owned(),
                modid.unwrap_or("").to_owned(),
                version.unwrap_or("").to_owned(),
                display_filename,
                status_label.to_owned(),
                loaders.join(","),
            ],
            name_indent: 0,
            record: ListRowRecord {
                index: index.to_owned(),
                name: name.to_owned(),
                modid: modid.map(str::to_owned),
                version: version.map(str::to_owned),
                path: path.to_owned(),
                filename: filename.to_owned(),
                source,
                status,
                loaders,
                failed_loaders,
                extra_declarations,
                error,
            },
        }
    }

    #[test]
    fn list_json_12_fields_tsv_escaping_and_plain_console_no_wrap() {
        let long_nested = "META-INF/jars/very-deeply-nested-subdirectory/extremely-long-module-archive-name-exceeding-80-columns.jar";
        let rows = [
            sample_row(
                "1-fabric",
                "Alpha\tMod",
                Some("alpha_id"),
                Some("1.2.3\nbeta"),
                "mods/pack\\alpha.jar.disabled",
                "pack\\alpha.jar.disabled",
                vec![long_nested.to_owned()],
                ModStatus::Disabled,
                vec!["fabric".into(), "forge".into()],
                vec!["neoforge".into()],
                2,
                None,
                "[Fabric] (+2 mods) [Forge]",
            ),
            sample_row(
                "2-neoforge",
                "broken",
                None,
                None,
                "mods/broken.jar.disabled",
                "broken.jar.disabled",
                Vec::new(),
                ModStatus::Disabled,
                Vec::new(),
                vec!["neoforge".into()],
                0,
                Some("corrupt neoforge.mods.toml".into()),
                "[NeoForge] [failed] corrupt neoforge.mods.toml",
            ),
        ];

        let output = Output {
            rows: &rows,
            columns: &ListColumn::ALL,
            width: None,
            ignored: 0,
            ignored_filenames: &[],
            cache: Some(CacheSummary {
                fully_cached: 1,
                partially_cached: 0,
                total: 2,
            }),
        };

        // JSON: 12 fields, lossless structured data
        let mut json_buf = Vec::new();
        crate::output::json::write_value(&mut json_buf, &output).unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&json_buf).unwrap();
        let arr = parsed.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["index"], "1-fabric");
        assert_eq!(arr[0]["path"], "mods/pack\\alpha.jar.disabled");
        assert_eq!(arr[0]["filename"], "pack\\alpha.jar.disabled");
        assert_eq!(arr[0]["source"], serde_json::json!([long_nested]));
        assert_eq!(arr[0]["status"], "disabled");
        assert_eq!(arr[0]["loaders"], serde_json::json!(["fabric", "forge"]));
        assert_eq!(arr[0]["failed_loaders"], serde_json::json!(["neoforge"]));
        assert_eq!(arr[0]["extra_declarations"], 2);
        assert!(arr[0]["error"].is_null());

        assert_eq!(arr[1]["index"], "2-neoforge");
        assert!(arr[1]["modid"].is_null());
        assert!(arr[1]["version"].is_null());
        assert_eq!(arr[1]["loaders"], serde_json::json!([]));
        assert_eq!(arr[1]["failed_loaders"], serde_json::json!(["neoforge"]));
        assert_eq!(arr[1]["error"], "corrupt neoforge.mods.toml");

        // TSV: escapes tabs/newlines/backslashes and omits summaries
        let mut tsv_buf = Vec::new();
        output.to_tsv(&mut tsv_buf, &ListColumn::ALL, true).unwrap();
        let tsv = String::from_utf8(tsv_buf).unwrap();
        assert_eq!(tsv.lines().count(), 3);
        assert!(tsv.contains("Alpha\\tMod\talpha_id\t1.2.3\\nbeta"));
        assert!(!tsv.contains("fully cached"));

        // Plain Console: zero ANSI, never wraps long nested paths at 80 columns
        let mut plain_buf = Vec::new();
        output.to_console(&mut plain_buf, ConsoleMode::Plain).unwrap();
        let plain = String::from_utf8(plain_buf).unwrap();
        assert!(!plain.contains("\x1b["));
        assert!(plain.contains(&format!(
            "  filename: mods/pack\\alpha.jar.disabled!{long_nested}\n"
        )));
        assert!(plain.contains("1 fully cached · 0 partially cached · 2 total items\n"));
    }
}
