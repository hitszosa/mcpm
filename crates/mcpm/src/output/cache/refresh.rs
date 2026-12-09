//! Unified output contracts for `mcpm-tools cache refresh {meta, ident}` (`Console` and `JSON`).

use std::{
    collections::BTreeMap,
    io::{self, Write},
    path::Path,
};

use kacco::operations::{
    cache::{
        Entry, IdentSnapshot,
        refresh::{IdentReceipt, MetaReceipt},
    },
    mods::identification::{QueryStatus, QuerySummary, SourceResolution},
};
use kacco_exec::error::PortableError;
use kacco_lib::{
    local::cache::{
        hash::Blake3Hash,
        mods::{ident::RefreshStatus, meta::CachedIdentification},
    },
    source::{FileMatch, SourceId},
};

use super::shared::{
    CacheColumn, cached_mod_meta_to_json, content_snapshot_to_json, metadata_state_to_json,
    write_entry_console,
};
use crate::{
    diagnostics,
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{
        ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson,
        shared::{mods::info as mods_info, source::model as source_model},
    },
};

/// Supported output modes for `mcpm-tools cache refresh {meta, ident}` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

const DETAIL_COLUMNS: [CacheColumn; 3] = [
    CacheColumn::Blake3,
    CacheColumn::Status,
    CacheColumn::File,
];

/// Complete batch report model for `mcpm-tools cache refresh meta --json`.
pub(crate) struct MetaOutput<'a> {
    pub(crate) loaders: &'a [String],
    pub(crate) force: bool,
    pub(crate) total: usize,
    pub(crate) succeeded: usize,
    pub(crate) failed: usize,
    pub(crate) entries: &'a [(Blake3Hash, Result<MetaReceipt, PortableError>)],
}

/// Complete batch report model for `mcpm-tools cache refresh ident --json`.
pub(crate) struct IdentOutput<'a> {
    pub(crate) sources: &'a [&'static str],
    pub(crate) force: bool,
    pub(crate) summary: &'a QuerySummary,
    pub(crate) publication_failed: usize,
    pub(crate) entries: &'a [(Blake3Hash, Result<IdentReceipt, PortableError>)],
}

/// Single-line Console status view for `cache refresh` (`--short` or failure notice).
pub(crate) struct ShortRow {
    pub(crate) id: Blake3Hash,
    pub(crate) status: QueryStatus,
}

/// Detailed Console view for a succeeded `cache refresh meta` entry.
pub(crate) struct MetaDetails<'a> {
    pub(crate) receipt: &'a MetaReceipt,
}

/// Detailed Console view for a succeeded/partial `cache refresh ident` entry.
pub(crate) struct IdentDetails<'a> {
    pub(crate) receipt: &'a IdentReceipt,
}

/// Console summary line for `cache refresh meta`.
pub(crate) struct MetaSummary {
    pub(crate) total: usize,
    pub(crate) succeeded: usize,
    pub(crate) failed: usize,
}

/// Console summary line for `cache refresh ident`.
pub(crate) struct IdentSummary {
    pub(crate) total: usize,
    pub(crate) succeeded: usize,
    pub(crate) partial_failed: usize,
    pub(crate) failed: usize,
}

/// Stable JSON wire specifications for `mcpm-tools cache refresh {meta, ident} --json`.
pub(crate) mod json {
    use std::collections::BTreeMap;

    use crate::output::{
        cache::shared::json::{CachedModMeta, ContentSnapshot, MetadataState},
        json::JsonOutput,
        shared::{error, source::model::json::FileMatch},
    };

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm-tools cache refresh meta --json`.
        pub(crate) struct MetaRefresh {
            kind: String,
            loaders: [String],
            force: bool,
            summary: {
                total: usize,
                succeeded: usize,
                failed: usize,
            },
            entries: [MetaRefreshEntry {
                blake3: String,
                status: String,
                content: Option<ContentSnapshot>,
                digest: Option<{
                    size: u64,
                    sha256: String,
                    metadata_version: u32,
                    identifications: BTreeMap<String, Option<CachedModMeta>>,
                }>,
                error: Option<error::json::Error>,
            }],
        }

        /// Top-level JSON object for `mcpm-tools cache refresh ident --json`.
        pub(crate) struct IdentRefresh {
            kind: String,
            sources: [String],
            force: bool,
            summary: {
                total: usize,
                succeeded: usize,
                partial_failed: usize,
                failed: usize,
                preparation_failed: usize,
                publication_failed: usize,
            },
            entries: [IdentRefreshEntry {
                blake3: String,
                overall_status: String,
                identification_status: Option<String>,
                sources: [SourceOutcome {
                    source: String,
                    status: String,
                    origin: Option<String>,
                    file: Option<FileMatch>,
                    error: Option<error::json::Error>,
                }],
                publication_errors: [PublicationError {
                    source: Option<String>,
                    error: error::json::Error,
                }],
                stored: Option<{
                    content: ContentSnapshot,
                    metadata_path: String,
                    state: MetadataState,
                    matches: BTreeMap<String, FileMatch>,
                }>,
                error: Option<error::json::Error>,
            }],
        }
    }

    impl JsonOutput for MetaRefresh {}
    impl JsonOutput for IdentRefresh {}
}

impl ToJson for MetaOutput<'_> {
    type Spec = json::MetaRefresh;

    fn to_json(&self) -> Self::Spec {
        use json::meta_refresh::{MetaRefreshEntry, Summary, meta_refresh_entry::Digest};

        let entries = self
            .entries
            .iter()
            .map(|(id, result)| match result {
                Ok(receipt) => MetaRefreshEntry {
                    blake3: id.to_string(),
                    status: "success".to_owned(),
                    content: Some(content_snapshot_to_json(&receipt.content)),
                    digest: receipt.digest.as_ref().map(|digest| Digest {
                        size: digest.size(),
                        sha256: digest.sha256().to_owned(),
                        metadata_version: digest.metadata_version(),
                        identifications: digest
                            .identifications()
                            .filter_map(|(loader, status)| match status {
                                CachedIdentification::Missing => None,
                                CachedIdentification::Unrecognized => {
                                    Some((loader.to_owned(), None))
                                }
                                CachedIdentification::Recognized(meta) => {
                                    Some((loader.to_owned(), Some(cached_mod_meta_to_json(meta))))
                                }
                            })
                            .collect::<BTreeMap<_, _>>(),
                    }),
                    error: None,
                },
                Err(err) => MetaRefreshEntry {
                    blake3: id.to_string(),
                    status: "failed".to_owned(),
                    content: None,
                    digest: None,
                    error: Some(diagnostics::to_error_json(err.as_inner())),
                },
            })
            .collect();

        json::MetaRefresh {
            kind: "meta".to_owned(),
            loaders: self.loaders.to_vec(),
            force: self.force,
            summary: Summary {
                total: self.total,
                succeeded: self.succeeded,
                failed: self.failed,
            },
            entries,
        }
    }
}

impl ToJson for IdentOutput<'_> {
    type Spec = json::IdentRefresh;

    fn to_json(&self) -> Self::Spec {
        use json::ident_refresh::{
            IdentRefreshEntry, Summary,
            ident_refresh_entry::{PublicationError, SourceOutcome, Stored},
        };

        let mut succeeded = 0;
        let entries = self
            .entries
            .iter()
            .map(|(id, result)| match result {
                Ok(receipt) => {
                    let overall = receipt.overall_status();
                    if overall == QueryStatus::Success {
                        succeeded += 1;
                    }
                    let sources = receipt
                        .identification
                        .sources
                        .iter()
                        .map(|source| SourceOutcome {
                            source: source.source.0.clone(),
                            status: source.match_status().to_owned(),
                            origin: source.origin().map(str::to_owned),
                            file: source.file().map(ToJson::to_json),
                            error: match &source.resolution {
                                SourceResolution::Failed(err) => {
                                    Some(diagnostics::to_error_json(err.as_inner()))
                                }
                                _ => None,
                            },
                        })
                        .collect();
                    let publication_errors = receipt
                        .publication_errors
                        .iter()
                        .map(|failure| PublicationError {
                            source: failure.source.as_ref().map(|s| s.0.clone()),
                            error: diagnostics::to_error_json(failure.error.as_inner()),
                        })
                        .collect();
                    let (stored, error) = match &receipt.observation {
                        Ok(obs) => (
                            Some(Stored {
                                content: content_snapshot_to_json(&obs.content),
                                metadata_path: obs.metadata_path.to_string_lossy().into_owned(),
                                state: metadata_state_to_json(&obs.info.state),
                                matches: obs
                                    .info
                                    .matches
                                    .iter()
                                    .map(|(source, file)| (source.clone(), file.to_json()))
                                    .collect::<BTreeMap<_, _>>(),
                            }),
                            None,
                        ),
                        Err(err) => (None, Some(diagnostics::to_error_json(err.as_inner()))),
                    };
                    IdentRefreshEntry {
                        blake3: id.to_string(),
                        overall_status: overall.stable_label().to_owned(),
                        identification_status: Some(
                            receipt.identification.status().stable_label().to_owned(),
                        ),
                        sources,
                        publication_errors,
                        stored,
                        error,
                    }
                }
                Err(err) => IdentRefreshEntry {
                    blake3: id.to_string(),
                    overall_status: QueryStatus::Failed.stable_label().to_owned(),
                    identification_status: None,
                    sources: Vec::new(),
                    publication_errors: Vec::new(),
                    stored: None,
                    error: Some(diagnostics::to_error_json(err.as_inner())),
                },
            })
            .collect();

        json::IdentRefresh {
            kind: "ident".to_owned(),
            sources: self.sources.iter().map(|s| (*s).to_owned()).collect(),
            force: self.force,
            summary: Summary {
                total: self.summary.total,
                succeeded,
                partial_failed: self.summary.partial_failed,
                failed: self.summary.failed,
                preparation_failed: self.summary.preparation_failed,
                publication_failed: self.publication_failed,
            },
            entries,
        }
    }
}

impl ToConsole for ShortRow {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut out = ConsoleWriter::new(out);
        let label = self.status.stable_label();
        let status = match self.status {
            QueryStatus::Success => style.success(label),
            QueryStatus::PartialFailed => style.warning(label),
            QueryStatus::Failed => style.danger(label),
        };
        writeln!(out, "{}  {status}", style.primary(self.id))
    }
}

impl ToConsole for MetaDetails<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut out = ConsoleWriter::new(out);
        write_entry_console(&mut out, &self.receipt.content, &DETAIL_COLUMNS, mode)?;
        if let Some(digest) = &self.receipt.digest {
            writeln!(
                out,
                "{}",
                style.muted(format!("Size: {} bytes", digest.size()))
            )?;
            writeln!(
                out,
                "{}",
                style.muted(format!("SHA-256: {}", digest.sha256()))
            )?;
            for (loader, metadata) in digest.identifications() {
                mods_info::write_meta_styled(
                    &mut out,
                    &self.receipt.content.file,
                    mods_info::View::cached(loader, metadata),
                    &style,
                )?;
            }
        }
        Ok(())
    }
}

impl ToConsole for IdentDetails<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut out = ConsoleWriter::new(out);
        writeln!(
            out,
            "Identification: {}",
            self.receipt.identification.status().stable_label()
        )?;
        if self.receipt.overall_status() != self.receipt.identification.status() {
            writeln!(
                out,
                "Overall result: {}",
                self.receipt.overall_status().stable_label()
            )?;
        }
        if let Ok(observation) = &self.receipt.observation {
            let results: Vec<_> = self
                .receipt
                .identification
                .sources
                .iter()
                .filter_map(|source| {
                    let status = match source.resolution {
                        SourceResolution::Cached(_) => RefreshStatus::Reused,
                        SourceResolution::Queried(Some(_)) => RefreshStatus::Matched,
                        SourceResolution::Queried(None) => RefreshStatus::Unmatched,
                        SourceResolution::Failed(_) | SourceResolution::Skipped => return None,
                    };
                    Some((source.source.clone(), status))
                })
                .collect();
            write_ident_info(
                &mut out,
                &observation.content,
                &observation.info,
                &observation.metadata_path,
                &results,
                mode,
                &style,
            )?;
        } else {
            writeln!(out, "Stored snapshot: unavailable")?;
        }
        Ok(())
    }
}

impl ToConsole for MetaSummary {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut out = ConsoleWriter::new(out);
        let succeeded = style.success(self.succeeded);
        let failed = if self.failed == 0 {
            self.failed.to_string()
        } else {
            style.danger(self.failed)
        };
        writeln!(
            out,
            "Refresh (meta): {} selected, {succeeded} succeeded, {failed} failed",
            self.total
        )
    }
}

impl ToConsole for IdentSummary {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut out = ConsoleWriter::new(out);
        let succeeded = style.success(self.succeeded);
        let partial_failed = if self.partial_failed == 0 {
            self.partial_failed.to_string()
        } else {
            style.warning(self.partial_failed)
        };
        let failed = if self.failed == 0 {
            self.failed.to_string()
        } else {
            style.danger(self.failed)
        };
        writeln!(
            out,
            "Refresh (ident): {} selected, {succeeded} succeeded, {partial_failed} partial_failed, {failed} failed",
            self.total
        )
    }
}

fn write_ident_info(
    out: &mut ConsoleWriter<'_>,
    content: &Entry,
    info: &IdentSnapshot,
    metadata_path: &Path,
    results: &[(SourceId, RefreshStatus)],
    mode: ConsoleMode,
    style: &OutputStyle,
) -> io::Result<()> {
    write_entry_console(out, content, &DETAIL_COLUMNS, mode)?;
    let count = info.matches.len();
    if count == 0 {
        writeln!(out, "{}none", style.muted("Stored matches: "))?;
    } else {
        writeln!(out, "{}{count}", style.muted("Stored matches: "))?;
        writeln!(
            out,
            "{}",
            style.muted(format!(
                "Metadata: {}",
                text(&metadata_path.to_string_lossy())
            ))
        )?;
    }
    for (source, result) in results {
        write_ident_source(
            &mut out.subwriter(),
            &source.0,
            Some(*result),
            info.matches.get(&source.0),
            style,
        )?;
    }
    for (source, file) in &info.matches {
        if !results.iter().any(|(selected, _)| selected.0 == *source) {
            write_ident_source(&mut out.subwriter(), source, None, Some(file), style)?;
        }
    }
    Ok(())
}

fn write_ident_source(
    out: &mut ConsoleWriter<'_>,
    source: &str,
    result: Option<RefreshStatus>,
    file: Option<&FileMatch>,
    style: &OutputStyle,
) -> io::Result<()> {
    writeln!(out)?;
    source_model::write_file_match_console(out, source, file, true, false, style)?;
    if let Some(result) = result {
        let label = match result {
            RefreshStatus::Reused => "reused",
            RefreshStatus::Matched => "matched",
            RefreshStatus::Unmatched => "unmatched",
        };
        let styled_label = match result {
            RefreshStatus::Reused | RefreshStatus::Matched => style.success(label),
            RefreshStatus::Unmatched => style.normal(label),
        };
        writeln!(out, "{}{styled_label}", style.muted("Result: "))?;
        if result == RefreshStatus::Unmatched && file.is_some() {
            writeln!(out, "{}", style.muted("Stored match: retained"))?;
        }
    } else {
        writeln!(out, "{}", style.muted("Stored match: previously saved"))?;
    }
    if file.is_some() {
        source_model::write_file_match_console(out, source, file, false, true, style)?;
    }
    Ok(())
}
