//! Shared output contract for `mods source identify` (`Console`, `TSV`, `JSON`).

use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

use clap::ValueEnum;
use kacco::operations::mods::identification::{
    CacheCoverage, QueryResult, QueryStatus, QuerySummary, SourceResolution, SourceResult,
};
use kacco_lib::source::{FileMatch, SourceId};

use crate::{
    display::{console::ConsoleWriter, style::text},
    output::{
        ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson, ToTsv, TsvColumn,
        shared::{error, source::model},
        tsv::{write_columns_header, write_columns_row},
    },
};

/// Output modes for `mods source identify` (`Console` on TTY, `TSV` on non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Selectable columns for `mods source identify` Console and TSV output.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum, Debug)]
#[value(rename_all = "snake_case")]
pub(crate) enum IdentifyColumn {
    Index,
    Path,
    Source,
    Project,
    Id,
    Filename,
    Size,
    Role,
    Status,
    #[value(alias = "query-status")]
    QueryStatus,
    #[value(alias = "cache-coverage")]
    CacheCoverage,
    Origin,
}

impl IdentifyColumn {
    pub(crate) const ALL: [Self; 9] = [
        Self::Index,
        Self::Path,
        Self::Source,
        Self::Project,
        Self::Id,
        Self::Filename,
        Self::Size,
        Self::Role,
        Self::Status,
    ];

    pub(crate) const OPTIONAL: [Self; 3] = [Self::QueryStatus, Self::CacheCoverage, Self::Origin];

    pub(crate) const ALL_WITH_OPTIONAL: [Self; 12] = [
        Self::Index,
        Self::Path,
        Self::Source,
        Self::Project,
        Self::Id,
        Self::Filename,
        Self::Size,
        Self::Role,
        Self::Status,
        Self::QueryStatus,
        Self::CacheCoverage,
        Self::Origin,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::Path => "path",
            Self::Source => "source",
            Self::Project => "project",
            Self::Id => "id",
            Self::Filename => "filename",
            Self::Size => "size",
            Self::Role => "role",
            Self::Status => "status",
            Self::QueryStatus => "query_status",
            Self::CacheCoverage => "cache_coverage",
            Self::Origin => "origin",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Index => "Index",
            Self::Path => "Path",
            Self::Source => "Source",
            Self::Project => "Project ID",
            Self::Id => "File ID",
            Self::Filename => "Filename",
            Self::Size => "Size",
            Self::Role => "Role",
            Self::Status => "Status",
            Self::QueryStatus => "Query status",
            Self::CacheCoverage => "Cache coverage",
            Self::Origin => "Origin",
        }
    }

    pub(crate) fn letter(self) -> char {
        match self {
            Self::Index => 'I',
            Self::Path => 'P',
            Self::Source => 'O',
            Self::Project => 'J',
            Self::Id => 'F',
            Self::Filename => 'A',
            Self::Size => 'B',
            Self::Role => 'R',
            Self::Status => 'S',
            Self::QueryStatus => 'Q',
            Self::CacheCoverage => 'C',
            Self::Origin => 'G',
        }
    }
}

impl TsvColumn for IdentifyColumn {
    const ALL: &'static [Self] = &Self::ALL_WITH_OPTIONAL;

    fn name(self) -> &'static str {
        IdentifyColumn::name(self)
    }
}

/// Stable JSON wire specifications for `mods source identify --json`.
pub(crate) mod json {
    use crate::output::{
        json::JsonOutput,
        shared::{error, source::model},
    };

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mods source identify --json`.
        pub(crate) struct IdentifyReport {
            summary: {
                total: usize,
                success: usize,
                partial_failed: usize,
                failed: usize,
                preparation_failed: usize,
                selection_failed: usize,
            },
            diagnostics: [error::json::Error],
            items: [Item {
                index: usize,
                path: String,
                query_status: Option<model::json::QueryStatus>,
                cache_coverage: Option<model::json::CacheCoverage>,
                error: Option<error::json::Error>,
                sources: [Source {
                    source: String,
                    status: #[serde(rename_all = "snake_case")] enum {
                        Matched,
                        Unmatched,
                        Failed,
                        Skipped,
                    },
                    origin: Option<#[serde(rename_all = "snake_case")] enum {
                        Cache,
                        Query,
                    }>,
                    project_id: Option<String>,
                    file_id: Option<String>,
                    filename: Option<String>,
                    size: Option<u64>,
                    role: Option<model::json::MatchedFileRole>,
                    hashes: Option<[model::json::FileHash]>,
                    error: Option<error::json::Error>,
                }],
            }],
        }
    }

    impl JsonOutput for IdentifyReport {}
}

/// One resolved source entry stored inside [`ItemOutcome::Resolved`] with pre-captured error JSON.
pub(crate) struct SourceRecord {
    pub(crate) source: String,
    pub(crate) resolution: SourceRecordState,
}

/// Frontend-owned per-source resolution snapshot (no backend error conversion needed inside `ToJson`).
pub(crate) enum SourceRecordState {
    Cached(FileMatch),
    Queried(Option<FileMatch>),
    Failed(error::json::Error),
    Skipped,
}

impl SourceRecord {
    /// Captures one backend [`SourceResult`], converting any failure via `capture_error`.
    pub(crate) fn from_backend(
        result: &SourceResult,
        mut capture_error: impl FnMut(&anyhow::Error) -> error::json::Error,
    ) -> Self {
        let resolution = match &result.resolution {
            SourceResolution::Cached(file) => SourceRecordState::Cached(file.clone()),
            SourceResolution::Queried(file) => SourceRecordState::Queried(file.clone()),
            SourceResolution::Failed(err) => {
                SourceRecordState::Failed(capture_error(err.as_inner()))
            }
            SourceResolution::Skipped => SourceRecordState::Skipped,
        };
        Self {
            source: result.source.0.clone(),
            resolution,
        }
    }
}

/// Outcome of identifying one file path in input order.
pub(crate) enum ItemOutcome {
    Resolved {
        query_status: QueryStatus,
        cache_coverage: CacheCoverage,
        sources: Vec<SourceRecord>,
    },
    Failed(error::json::Error),
}

/// One 1-based file identification entry in input order.
pub(crate) struct ItemEntry {
    pub(crate) index: usize,
    pub(crate) path: PathBuf,
    pub(crate) outcome: ItemOutcome,
}

/// Unified non-interactive output model for `mods source identify` (`JSON` report).
pub(crate) struct Output {
    pub(crate) summary: QuerySummary,
    pub(crate) diagnostics: Vec<error::json::Error>,
    pub(crate) items: Vec<ItemEntry>,
}

impl ToJson for Output {
    type Spec = json::IdentifyReport;

    fn to_json(&self) -> Self::Spec {
        use json::identify_report::{
            Item, Summary,
            item::{
                Source,
                source::{Origin, Status},
            },
        };

        let items = self
            .items
            .iter()
            .map(|entry| {
                let path = entry.path.to_string_lossy().into_owned();
                match &entry.outcome {
                    ItemOutcome::Resolved {
                        query_status,
                        cache_coverage,
                        sources,
                    } => {
                        let json_sources = sources
                            .iter()
                            .map(|source| match &source.resolution {
                                SourceRecordState::Cached(file) => matched_source_json(
                                    &source.source,
                                    Status::Matched,
                                    Some(Origin::Cache),
                                    file,
                                ),
                                SourceRecordState::Queried(Some(file)) => matched_source_json(
                                    &source.source,
                                    Status::Matched,
                                    Some(Origin::Query),
                                    file,
                                ),
                                SourceRecordState::Queried(None) => Source {
                                    source: source.source.clone(),
                                    status: Status::Unmatched,
                                    origin: Some(Origin::Query),
                                    project_id: None,
                                    file_id: None,
                                    filename: None,
                                    size: None,
                                    role: None,
                                    hashes: None,
                                    error: None,
                                },
                                SourceRecordState::Failed(err) => Source {
                                    source: source.source.clone(),
                                    status: Status::Failed,
                                    origin: Some(Origin::Query),
                                    project_id: None,
                                    file_id: None,
                                    filename: None,
                                    size: None,
                                    role: None,
                                    hashes: None,
                                    error: Some(err.clone()),
                                },
                                SourceRecordState::Skipped => Source {
                                    source: source.source.clone(),
                                    status: Status::Skipped,
                                    origin: None,
                                    project_id: None,
                                    file_id: None,
                                    filename: None,
                                    size: None,
                                    role: None,
                                    hashes: None,
                                    error: None,
                                },
                            })
                            .collect();
                        Item {
                            index: entry.index,
                            path,
                            query_status: Some(query_status.to_json()),
                            cache_coverage: Some(cache_coverage.to_json()),
                            error: None,
                            sources: json_sources,
                        }
                    }
                    ItemOutcome::Failed(err) => Item {
                        index: entry.index,
                        path,
                        query_status: None,
                        cache_coverage: None,
                        error: Some(err.clone()),
                        sources: Vec::new(),
                    },
                }
            })
            .collect();

        json::IdentifyReport {
            summary: Summary {
                total: self.summary.total,
                success: self.summary.success,
                partial_failed: self.summary.partial_failed,
                failed: self.summary.failed,
                preparation_failed: self.summary.preparation_failed,
                selection_failed: self.summary.selection_failed,
            },
            diagnostics: self.diagnostics.clone(),
            items,
        }
    }
}

fn matched_source_json(
    source: &str,
    status: json::identify_report::item::source::Status,
    origin: Option<json::identify_report::item::source::Origin>,
    file: &FileMatch,
) -> json::identify_report::item::Source {
    json::identify_report::item::Source {
        source: source.to_owned(),
        status,
        origin,
        project_id: Some(file.reference.project.id.0.clone()),
        file_id: Some(file.reference.id.0.clone()),
        filename: Some(file.filename.clone()),
        size: Some(file.size),
        role: Some(file.role.to_json()),
        hashes: Some(file.hashes.iter().map(ToJson::to_json).collect()),
        error: None,
    }
}

/// Streaming view of one file's identification [`QueryResult`] for Console and TSV output.
pub(crate) struct ResultView<'a> {
    pub(crate) index: usize,
    pub(crate) path: &'a Path,
    pub(crate) result: &'a QueryResult,
    pub(crate) columns: &'a [IdentifyColumn],
}

impl ToConsole for ResultView<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        for source in &self.result.sources {
            let view = MatchView::from_result(self.index, self.path, self.result, source);
            let mut console = ConsoleWriter::new(out);
            view.write_console_with_mode(&mut console, self.columns, mode)?;
            writeln!(console)?;
        }
        Ok(())
    }
}

impl ToTsv for ResultView<'_> {
    type Column = IdentifyColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        write_columns_header(out, headers, columns)?;
        for source in &self.result.sources {
            let view = MatchView::from_result(self.index, self.path, self.result, source);
            view.write_tsv_row(out, columns)?;
        }
        Ok(())
    }
}

/// Borrows one match for consistent standalone and nested metadata Console/TSV presentation.
pub(crate) struct MatchView<'a> {
    index: usize,
    path: &'a Path,
    source: &'a SourceId,
    found: Option<&'a FileMatch>,
    identification: Option<(&'a QueryResult, &'a SourceResult)>,
}

impl<'a> MatchView<'a> {
    pub(crate) fn from_result(
        index: usize,
        path: &'a Path,
        result: &'a QueryResult,
        source: &'a SourceResult,
    ) -> Self {
        Self {
            index,
            path,
            source: &source.source,
            found: source.file(),
            identification: Some((result, source)),
        }
    }

    /// Renders this match under an explicit [`ConsoleMode`] (`Interactive` or `Plain`).
    pub(crate) fn write_console_with_mode(
        &self,
        out: &mut ConsoleWriter<'_>,
        columns: &[IdentifyColumn],
        mode: ConsoleMode,
    ) -> io::Result<()> {
        let style = mode.style();
        for column in columns {
            let value = self.value(*column);
            if value.is_empty() && self.found.is_none() && columns.len() > 1 {
                continue;
            }
            let rendered = if value.is_empty() {
                style.muted("unavailable")
            } else {
                let escaped = text(&value);
                match column {
                    IdentifyColumn::Filename => style.primary(escaped),
                    IdentifyColumn::Source => style.source(&self.source.0, &escaped),
                    IdentifyColumn::Id => style.secondary(escaped),
                    IdentifyColumn::Project => style.important(escaped),
                    IdentifyColumn::Status if self.found.is_some() => style.success(escaped),
                    IdentifyColumn::Status => style.normal(escaped),
                    IdentifyColumn::Size => style.muted(format!("{escaped} bytes")),
                    _ => style.muted(escaped),
                }
            };
            model::write_match_field(out, column.label(), &rendered, &style)?;
        }
        Ok(())
    }

    pub(crate) fn write_tsv_row(
        &self,
        out: &mut impl Write,
        columns: &[IdentifyColumn],
    ) -> io::Result<()> {
        write_columns_row(out, columns, |column| self.value(column))
    }

    fn value(&self, column: IdentifyColumn) -> String {
        match column {
            IdentifyColumn::Index => self.index.to_string(),
            IdentifyColumn::Path => self.path.to_string_lossy().into_owned(),
            IdentifyColumn::Source => self.source.0.clone(),
            IdentifyColumn::Status => self
                .identification
                .map(|(_, source)| source.match_status())
                .unwrap_or(if self.found.is_some() {
                    "matched"
                } else {
                    "unmatched"
                })
                .into(),
            IdentifyColumn::QueryStatus => self
                .identification
                .map(|(result, _)| result.status().as_str())
                .unwrap_or_default()
                .into(),
            IdentifyColumn::CacheCoverage => self
                .identification
                .map(|(result, _)| result.cache_coverage().as_str())
                .unwrap_or_default()
                .into(),
            IdentifyColumn::Origin => self
                .identification
                .and_then(|(_, source)| source.origin())
                .unwrap_or_default()
                .into(),
            _ => self
                .found
                .map(|file| match column {
                    IdentifyColumn::Project => file.reference.project.id.0.clone(),
                    IdentifyColumn::Id => file.reference.id.0.clone(),
                    IdentifyColumn::Filename => file.filename.clone(),
                    IdentifyColumn::Size => file.size.to_string(),
                    IdentifyColumn::Role => file.role.stable_label().into(),
                    _ => unreachable!(),
                })
                .unwrap_or_default(),
        }
    }
}
