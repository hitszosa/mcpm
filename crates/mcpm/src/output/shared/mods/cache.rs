//! Unified output contract for `mods cache` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco::operations::mods::{
    cache::{Record, Status, Summary, record::Method},
    identification::SourceResolution,
};

use crate::{
    diagnostics,
    display::{console::ConsoleWriter, style::text},
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

/// Supported output modes for `mods cache` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mods cache` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) files: &'a [Record],
    pub(crate) selection_errors: &'a [anyhow::Error],
    pub(crate) summary: &'a Summary,
    pub(crate) details: bool,
}

/// Streaming Console view for a single cached mod file record (`--details`).
pub(crate) struct FileDetails<'a>(pub(crate) &'a Record);

/// Streaming Console view for the final mod cache summary line.
pub(crate) struct SummaryView<'a>(pub(crate) &'a Summary);

/// Stable JSON wire specifications for `mods cache --json`.
pub(crate) mod json {
    use crate::output::{
        json::JsonOutput,
        shared::{error, source::model},
    };

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mods cache --json`.
        pub(crate) struct Cache {
            files: [File {
                path: String,
                id: Option<String>,
                published: Option<bool>,
                method: Option<#[serde(rename_all = "snake_case")] enum {
                    Copy,
                    HardLink,
                }>,
                status: Option<#[serde(rename_all = "snake_case")] enum {
                    Available,
                    NotFound,
                    Unavailable,
                }>,
                reason: Option<String>,
                data_path: Option<String>,
                digest_path: Option<String>,
                metadata_requested: bool,
                overall_status: model::json::QueryStatus,
                query_status: Option<model::json::QueryStatus>,
                cache_coverage: Option<model::json::CacheCoverage>,
                identification: Option<{
                    sources: [Source {
                        source: String,
                        cache_id: Option<String>,
                        resolution: {
                            kind: #[serde(rename_all = "snake_case")] enum {
                                Cached,
                                Queried,
                                Failed,
                                Skipped,
                            },
                            file: Option<model::json::FileMatch>,
                            error: Option<error::json::Error>,
                        },
                    }],
                }>,
                failed_stage: Option<#[serde(rename_all = "snake_case")] enum {
                    Import,
                    Metadata,
                    Ident,
                }>,
                error: Option<error::json::Error>,
                identification_error: Option<error::json::Error>,
                publication_errors: [PublicationError {
                    source: Option<String>,
                    error: error::json::Error,
                }],
            }],
            selection_errors: [error::json::Error],
            summary: {
                files: usize,
                failed_files: usize,
                partial_failed_files: usize,
                selection_failures: usize,
                objects_added: usize,
                objects_reused: usize,
            },
        }
    }

    impl JsonOutput for Cache {}
}

impl ToJson for Output<'_> {
    type Spec = json::Cache;

    fn to_json(&self) -> Self::Spec {
        use json::cache::Summary as JsonSummary;

        json::Cache {
            files: self.files.iter().map(file_to_json).collect(),
            selection_errors: self
                .selection_errors
                .iter()
                .map(diagnostics::to_error_json)
                .collect(),
            summary: JsonSummary {
                files: self.summary.files,
                failed_files: self.summary.failed_files,
                partial_failed_files: self.summary.partial_failed_files,
                selection_failures: self.summary.selection_failures,
                objects_added: self.summary.objects_added,
                objects_reused: self.summary.objects_reused,
            },
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        if self.details {
            for record in self.files {
                FileDetails(record).to_console(out, mode)?;
            }
        }
        SummaryView(self.summary).to_console(out, mode)?;
        out.flush()
    }
}

impl ToConsole for FileDetails<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let file = self.0;
        let style = mode.style();
        let mut console = ConsoleWriter::new(out);
        writeln!(
            console,
            "{}",
            style.muted(format!("File: {}", text(&file.path.to_string_lossy())))
        )?;
        let mut sub = console.subwriter();
        if let Some(id) = file.id.as_deref() {
            writeln!(sub, "BLAKE3: {}", style.primary(id))?;
        }
        if let Some(published) = file.published {
            writeln!(
                sub,
                "Object: {}",
                if published { "added" } else { "reused" }
            )?;
        }
        if let Some(method) = file.method {
            writeln!(sub, "Method: {}", method.as_str())?;
        }
        writeln!(sub, "Overall result: {}", text(file.overall_status().as_str()))?;
        if let Some(status) = file.identification.as_ref().map(|result| result.status()) {
            writeln!(sub, "Identification result: {}", text(status.as_str()))?;
        }
        if let Some(stage) = file.failed_stage {
            writeln!(
                sub,
                "Result: {}",
                style.danger(format!("{} failed", stage.as_str()))
            )?;
        }
        if let Some(status) = file.status.filter(|_| file.metadata_requested) {
            writeln!(sub, "Metadata: {}", status.as_str())?;
            if let Some(reason) = file.reason.as_deref() {
                writeln!(sub, "Reason: {}", text(reason))?;
            }
        }
        for source in file
            .identification
            .iter()
            .flat_map(|result| &result.sources)
        {
            let label = match &source.resolution {
                SourceResolution::Cached(_) => "cached",
                _ => source.match_status(),
            };
            writeln!(sub, "Identification ({}): {label}", text(&source.source.0))?;
        }
        Ok(())
    }
}

impl ToConsole for SummaryView<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let s = self.0;
        let mut console = ConsoleWriter::new(out);
        writeln!(console)?;
        match mode {
            ConsoleMode::Interactive => {
                let style = mode.style();
                writeln!(
                    console,
                    "{}",
                    style.muted(format!(
                        "{} files · {} objects added · {} objects reused · {} files failed · {} files partially failed · {} selection failures",
                        s.files,
                        s.objects_added,
                        s.objects_reused,
                        s.failed_files,
                        s.partial_failed_files,
                        s.selection_failures
                    ))
                )?;
            }
            ConsoleMode::Plain => {
                writeln!(
                    console,
                    "Summary: {} files, {} objects added, {} objects reused, {} failed, {} partial_failed, {} selection_failures",
                    s.files,
                    s.objects_added,
                    s.objects_reused,
                    s.failed_files,
                    s.partial_failed_files,
                    s.selection_failures
                )?;
            }
        }
        Ok(())
    }
}

/// Renders one completed cache stage message to stdout for Console mode.
pub(crate) fn write_stage_success(
    out: &mut impl Write,
    message: &str,
    mode: ConsoleMode,
) -> io::Result<()> {
    let style = mode.style();
    let mut console = ConsoleWriter::new(out);
    writeln!(console, "{}", style.success(message))
}

fn file_to_json(record: &Record) -> json::cache::File {
    use json::cache::file::{
        FailedStage, Identification, Method as JsonMethod, PublicationError, Status as JsonStatus,
        identification::{
            Source,
            source::{Resolution, resolution::Kind},
        },
    };
    use kacco::operations::mods::cache::Stage;

    let identification = record.identification.as_ref().map(|result| Identification {
        sources: result
            .sources
            .iter()
            .map(|source| {
                let resolution = match &source.resolution {
                    SourceResolution::Cached(file) => Resolution {
                        kind: Kind::Cached,
                        file: Some(file.to_json()),
                        error: None,
                    },
                    SourceResolution::Queried(file) => Resolution {
                        kind: Kind::Queried,
                        file: file.as_ref().map(ToJson::to_json),
                        error: None,
                    },
                    SourceResolution::Failed(error) => Resolution {
                        kind: Kind::Failed,
                        file: None,
                        error: Some(diagnostics::to_error_json(error.as_inner())),
                    },
                    SourceResolution::Skipped => Resolution {
                        kind: Kind::Skipped,
                        file: None,
                        error: None,
                    },
                };
                Source {
                    source: source.source.0.clone(),
                    cache_id: source.cache_id.as_ref().map(|id| id.0.clone()),
                    resolution,
                }
            })
            .collect(),
    });

    json::cache::File {
        path: record.path.to_string_lossy().into_owned(),
        id: record.id.clone(),
        published: record.published,
        method: record.method.map(|method| match method {
            Method::Copy => JsonMethod::Copy,
            Method::HardLink => JsonMethod::HardLink,
        }),
        status: record.status.map(|status| match status {
            Status::Available => JsonStatus::Available,
            Status::NotFound => JsonStatus::NotFound,
            Status::Unavailable => JsonStatus::Unavailable,
        }),
        reason: record.reason.clone(),
        data_path: record
            .data_path
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned()),
        digest_path: record
            .digest_path
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned()),
        metadata_requested: record.metadata_requested,
        overall_status: record.overall_status().to_json(),
        query_status: record
            .identification
            .as_ref()
            .map(|result| result.status().to_json()),
        cache_coverage: record
            .identification
            .as_ref()
            .map(|result| result.cache_coverage().to_json()),
        identification,
        failed_stage: record.failed_stage.map(|stage| match stage {
            Stage::Import => FailedStage::Import,
            Stage::Metadata => FailedStage::Metadata,
            Stage::Ident => FailedStage::Ident,
        }),
        error: record
            .error
            .as_ref()
            .map(|error| diagnostics::to_error_json(error.as_inner())),
        identification_error: record
            .identification_error
            .as_ref()
            .map(|error| diagnostics::to_error_json(error.as_inner())),
        publication_errors: record
            .publication_errors
            .iter()
            .map(|failure| PublicationError {
                source: failure.source.as_ref().map(|source| source.0.clone()),
                error: diagnostics::to_error_json(failure.error.as_inner()),
            })
            .collect(),
    }
}
