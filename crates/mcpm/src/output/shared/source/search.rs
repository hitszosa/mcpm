//! Shared output contract for `mods source search` (`TUI`, `Console`, `TSV`, `JSON`).

use std::io::{self, Write};

use clap::ValueEnum;
use kacco_lib::source::{ProjectInfo, SearchPage};
use unicode_width::UnicodeWidthStr;

use crate::{
    display::style::{OutputStyle, text},
    output::{
        ConsoleMode, ModeSpec, ToConsole, ToJson, ToTsv, TsvColumn,
        shared::error,
        tsv::{write_columns_header, write_columns_row},
    },
};

/// Default output modes for `mods source search` (`TUI` on TTY, `TSV` on non-TTY).
pub(crate) const MODE: ModeSpec = ModeSpec::tui_table();

/// Output modes when explicit column selection flags (`-C`/`--columns`/`--column`) are passed.
pub(crate) const COLUMNS_MODE: ModeSpec = ModeSpec::tui_table().with_console_tty_default();

/// Selects the effective [`ModeSpec`] for `mods source search`.
pub(crate) const fn mode(explicit_columns: bool) -> ModeSpec {
    if explicit_columns {
        COLUMNS_MODE
    } else {
        MODE
    }
}

/// Selectable columns for `mods source search` Console and TSV output.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum, Debug)]
#[value(rename_all = "snake_case")]
pub(crate) enum SearchColumn {
    Index,
    Source,
    Name,
    Slug,
    Id,
    Summary,
    Url,
}

impl SearchColumn {
    pub(crate) const ALL: [Self; 7] = [
        Self::Index,
        Self::Source,
        Self::Name,
        Self::Slug,
        Self::Id,
        Self::Summary,
        Self::Url,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::Source => "source",
            Self::Name => "name",
            Self::Slug => "slug",
            Self::Id => "id",
            Self::Summary => "summary",
            Self::Url => "url",
        }
    }

    pub(crate) fn letter(self) -> char {
        match self {
            Self::Index => 'I',
            Self::Source => 'O',
            Self::Name => 'N',
            Self::Slug => 'S',
            Self::Id => 'P',
            Self::Summary => 'D',
            Self::Url => 'U',
        }
    }
}

impl TsvColumn for SearchColumn {
    const ALL: &'static [Self] = &Self::ALL;

    fn name(self) -> &'static str {
        SearchColumn::name(self)
    }
}

/// Per-source search outcome captured for unified non-interactive rendering.
pub(crate) enum SourceOutcome<'a> {
    Ok(&'a SearchPage),
    Err(error::json::Error),
}

/// One configured source's metadata and search outcome in query order.
pub(crate) struct SourceEntry<'a> {
    pub(crate) source_id: &'a str,
    pub(crate) display_name: &'a str,
    pub(crate) outcome: SourceOutcome<'a>,
}

/// Unified non-interactive output model for `mods source search` (`Console`, `TSV`, `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) query: &'a str,
    pub(crate) offset: u64,
    pub(crate) limit: u32,
    pub(crate) sources: Vec<SourceEntry<'a>>,
    pub(crate) console_columns: &'a [SearchColumn],
    pub(crate) explicit_columns: bool,
}

/// Stable JSON wire specifications for `mods source search --json`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, shared::error};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mods source search --json`.
        pub(crate) struct SearchReport {
            query: String,
            offset: u64,
            limit: u32,
            sources: [Source {
                source: String,
                offset: u64,
                limit: u32,
                count: usize,
                total: Option<u64>,
                error: Option<error::json::Error>,
            }],
            items: [Item {
                index: u64,
                source: String,
                id: String,
                slug: Option<String>,
                name: String,
                summary: String,
                loaders: [String],
                game_versions: [String],
                categories: [String],
                url: Option<String>,
                icon_url: Option<String>,
            }],
        }
    }

    impl JsonOutput for SearchReport {}
}

impl ToJson for Output<'_> {
    type Spec = json::SearchReport;

    fn to_json(&self) -> Self::Spec {
        use json::search_report::{Item, Source};

        let mut sources = Vec::with_capacity(self.sources.len());
        let mut items = Vec::new();
        for entry in &self.sources {
            match &entry.outcome {
                SourceOutcome::Ok(page) => {
                    sources.push(Source {
                        source: entry.source_id.to_owned(),
                        offset: page.offset,
                        limit: self.limit,
                        count: page.projects.len(),
                        total: page.total,
                        error: None,
                    });
                    for (index, project) in page.projects.iter().enumerate() {
                        items.push(Item {
                            index: page.offset + index as u64 + 1,
                            source: project.reference.source.0.clone(),
                            id: project.reference.id.0.clone(),
                            slug: project.slug.clone(),
                            name: project.name.clone(),
                            summary: project.summary.clone(),
                            loaders: project.loaders.clone(),
                            game_versions: project.game_versions.clone(),
                            categories: project.categories.clone(),
                            url: project.website_url.as_ref().map(ToString::to_string),
                            icon_url: project.icon_url.as_ref().map(ToString::to_string),
                        });
                    }
                }
                SourceOutcome::Err(err) => {
                    sources.push(Source {
                        source: entry.source_id.to_owned(),
                        offset: self.offset,
                        limit: self.limit,
                        count: 0,
                        total: None,
                        error: Some(err.clone()),
                    });
                }
            }
        }

        json::SearchReport {
            query: self.query.to_owned(),
            offset: self.offset,
            limit: self.limit,
            sources,
            items,
        }
    }
}

impl ToTsv for Output<'_> {
    type Column = SearchColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        let any_ok = self
            .sources
            .iter()
            .any(|entry| matches!(entry.outcome, SourceOutcome::Ok(_)));
        if any_ok {
            write_columns_header(out, headers, columns)?;
        }
        for entry in &self.sources {
            let SourceOutcome::Ok(page) = entry.outcome else {
                continue;
            };
            for (index, project) in page.projects.iter().enumerate() {
                write_columns_row(out, columns, |column| {
                    cell_value(column, page.offset, index, project)
                })?;
            }
        }
        Ok(())
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let multiple = self.sources.len() > 1;
        let mut wrote_section = false;
        for entry in &self.sources {
            let SourceOutcome::Ok(page) = entry.outcome else {
                continue;
            };
            match mode {
                ConsoleMode::Interactive => {
                    if multiple {
                        write_interactive_heading(
                            out,
                            entry.source_id,
                            entry.display_name,
                            page,
                            !wrote_section,
                        )?;
                        wrote_section = true;
                    }
                    write_interactive_page(out, page, self.console_columns)?;
                }
                ConsoleMode::Plain => {
                    if multiple || !self.explicit_columns {
                        write_plain_heading(out, entry.display_name, page, !wrote_section)?;
                        wrote_section = true;
                    }
                    write_plain_page(out, page, self.console_columns, self.explicit_columns)?;
                }
            }
        }
        Ok(())
    }
}

fn write_interactive_heading(
    out: &mut impl Write,
    source_id: &str,
    display_name: &str,
    page: &SearchPage,
    first: bool,
) -> io::Result<()> {
    let style = OutputStyle::new();
    if !first {
        writeln!(out)?;
    }
    let range = if page.projects.is_empty() {
        "0".into()
    } else {
        format!(
            "{}–{}",
            page.offset + 1,
            page.offset + page.projects.len() as u64
        )
    };
    let total = page
        .total
        .map_or_else(|| "?".into(), |total| total.to_string());
    writeln!(
        out,
        "{} {}",
        style.source(source_id, &text(display_name)),
        style.muted(format!("· {range} / {total}"))
    )?;
    if page.projects.is_empty() {
        writeln!(out, "{}", style.muted("No matching projects."))?;
    }
    Ok(())
}

fn write_plain_heading(
    out: &mut impl Write,
    display_name: &str,
    page: &SearchPage,
    first: bool,
) -> io::Result<()> {
    if !first {
        writeln!(out)?;
    }
    let range = if page.projects.is_empty() {
        "0".into()
    } else {
        format!(
            "{}-{}",
            page.offset + 1,
            page.offset + page.projects.len() as u64
        )
    };
    let total = page
        .total
        .map_or_else(|| "?".into(), |total| total.to_string());
    writeln!(out, "{} ({range} / {total})", text(display_name))?;
    if page.projects.is_empty() {
        writeln!(out, "No matching projects.")?;
    }
    Ok(())
}

fn write_interactive_page(
    out: &mut impl Write,
    page: &SearchPage,
    columns: &[SearchColumn],
) -> io::Result<()> {
    let rows: Vec<Vec<String>> = page
        .projects
        .iter()
        .enumerate()
        .map(|(index, project)| {
            columns
                .iter()
                .map(|column| text(&cell_value(*column, page.offset, index, project)))
                .collect()
        })
        .collect();
    if rows.is_empty() {
        return Ok(());
    }
    let style = OutputStyle::new();
    let mut widths: Vec<usize> = (0..columns.len())
        .map(|column| {
            rows.iter()
                .map(|row| row[column].width())
                .max()
                .unwrap_or(1)
                .max(1)
        })
        .collect();
    let available = textwrap::termwidth().saturating_sub(1);
    let gaps = columns.len().saturating_sub(1) * 2;
    // A very narrow terminal stacks cells, preserving every field in full.
    if available < columns.len() + gaps {
        for row in &rows {
            for (column, value) in columns.iter().zip(row) {
                for line in textwrap::wrap(value, available.max(1)) {
                    writeln!(out, "{}", paint(&style, *column, value, &line))?;
                }
            }
            writeln!(out)?;
        }
        return Ok(());
    }
    while widths.iter().sum::<usize>() + gaps > available {
        let widest = widths
            .iter()
            .enumerate()
            .max_by_key(|(_, width)| *width)
            .unwrap()
            .0;
        widths[widest] -= 1;
    }
    for row in &rows {
        let cells: Vec<_> = row
            .iter()
            .zip(&widths)
            .map(|(value, width)| textwrap::wrap(value, *width))
            .collect();
        let lines = cells.iter().map(Vec::len).max().unwrap_or(1);
        for line in 0..lines {
            for (index, column) in columns.iter().enumerate() {
                let value = cells[index].get(line).map(|s| s.as_ref()).unwrap_or("");
                write!(out, "{}", paint(&style, *column, &row[index], value))?;
                if index + 1 < columns.len() {
                    write!(
                        out,
                        "{}",
                        " ".repeat(widths[index].saturating_sub(value.width()) + 2)
                    )?;
                }
            }
            writeln!(out)?;
        }
    }
    Ok(())
}

fn write_plain_page(
    out: &mut impl Write,
    page: &SearchPage,
    columns: &[SearchColumn],
    explicit_columns: bool,
) -> io::Result<()> {
    for (index, project) in page.projects.iter().enumerate() {
        if explicit_columns {
            let values: Vec<_> = columns
                .iter()
                .map(|column| text(&cell_value(*column, page.offset, index, project)))
                .collect();
            writeln!(out, "{}", values.join("  "))?;
            continue;
        }
        let number = page.offset + index as u64 + 1;
        let slug = project
            .slug
            .as_deref()
            .map(|slug| format!(" (slug: {})", text(slug)))
            .unwrap_or_default();
        writeln!(
            out,
            "{number}. {} [{} / {}]{slug}",
            text(&project.name),
            text(&project.reference.source.0),
            text(&project.reference.id.0),
        )?;
        if !project.summary.is_empty() {
            writeln!(out, "  Summary: {}", text(&project.summary))?;
        }
        if let Some(url) = &project.website_url {
            writeln!(out, "  URL: {}", text(url.as_str()))?;
        }
    }
    Ok(())
}

fn cell_value(column: SearchColumn, offset: u64, index: usize, project: &ProjectInfo) -> String {
    match column {
        SearchColumn::Index => (offset + index as u64 + 1).to_string(),
        SearchColumn::Source => project.reference.source.0.clone(),
        SearchColumn::Name => project.name.clone(),
        SearchColumn::Slug => project.slug.clone().unwrap_or_default(),
        SearchColumn::Id => project.reference.id.0.clone(),
        SearchColumn::Summary => project.summary.clone(),
        SearchColumn::Url => project
            .website_url
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
    }
}

fn paint(style: &OutputStyle, column: SearchColumn, full_value: &str, fragment: &str) -> String {
    match column {
        SearchColumn::Name => style.primary(fragment),
        SearchColumn::Source => style.source(full_value, fragment),
        SearchColumn::Summary => style.muted(fragment),
        _ => style.muted(fragment),
    }
}
