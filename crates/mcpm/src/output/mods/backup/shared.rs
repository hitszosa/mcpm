//! Shared `mods backup` output schemas, transfer metric aggregation, and Console primitives.

use std::{
    borrow::Cow,
    io::{self, Write},
};

use kacco::operations::mods::backup::{
    BackupOperation as Operation, FileDisposition, FileRecord, FileSource, Manifest, Outcome,
};
use kacco_lib::local::{cache::TransferMethod, mcmod::backup::Stage};
use kacco_rich::rich;

use crate::{
    display::{
        console::ConsoleWriter,
        rich::tip,
        size::{binary, size},
        style::{OutputStyle, text},
    },
    output::ConsoleMode,
};

pub(crate) use crate::output::shared::file_progress::FileProgress;

/// Stable JSON wire sub-structures shared across `mods backup` subcommands.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Stable manifest file record reused by `verify`, `checksum`, and `verify-with`.
        pub(crate) struct FileRecord {
            path: String,
            blake3: String,
            size: u64,
        }

        /// Stable transferred/archived file record reused by `create` and `apply`.
        pub(crate) struct BackupFile {
            path: String,
            blake3: String,
            size: u64,
            method: #[serde(rename_all = "snake_case")] enum {
                Copy,
                HardLink,
                CacheOnly,
            },
            source: Option<#[serde(rename_all = "snake_case")] enum {
                Backup,
                Cache,
            }>,
        }
    }

    impl JsonOutput for FileRecord {}
    impl JsonOutput for BackupFile {}
}

/// Single-source-of-truth transfer statistics shared by Console rendering and JSON projection.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TransferStats {
    pub(crate) file_count: usize,
    pub(crate) manifest_size: u64,
    pub(crate) size: u128,
    pub(crate) actual_size: u128,
    pub(crate) shared_size: u128,
    pub(crate) copied: usize,
    pub(crate) hard_linked: usize,
    pub(crate) from_backup: usize,
    pub(crate) from_cache: usize,
}

impl TransferStats {
    pub(crate) fn from_backend(outcome: &Outcome) -> Self {
        let manifest_size = outcome.manifest_size();
        let mut size = u128::from(manifest_size);
        let (mut shared_size, mut copied, mut hard_linked, mut from_backup, mut from_cache) =
            (0_u128, 0, 0, 0, 0);
        for (record, disposition) in outcome.files() {
            let bytes = u128::from(record.size());
            size += bytes;
            if let FileDisposition::Transferred { source, method } = disposition {
                match TransferMethod::from(method) {
                    TransferMethod::Copy => copied += 1,
                    TransferMethod::HardLink => {
                        shared_size += bytes;
                        hard_linked += 1;
                    }
                }
                match source {
                    FileSource::Backup => from_backup += 1,
                    FileSource::Cache => from_cache += 1,
                }
            }
        }
        let actual_size = if outcome.operation() == Operation::CreateCacheOnly {
            u128::from(manifest_size)
        } else {
            size - shared_size
        };
        Self {
            file_count: outcome.manifest().files().len(),
            manifest_size,
            size,
            actual_size,
            shared_size,
            copied,
            hard_linked,
            from_backup,
            from_cache,
        }
    }
}

/// Projects a backend [`FileRecord`] into its stable JSON wire representation.
pub(crate) fn file_record_to_json(record: &FileRecord) -> json::FileRecord {
    json::FileRecord {
        path: record.path().to_owned(),
        blake3: record.blake3().to_string(),
        size: record.size(),
    }
}

/// Projects all per-file records of a transfer [`Outcome`] into stable JSON wire records.
pub(crate) fn backup_files_to_json(outcome: &Outcome) -> Vec<json::BackupFile> {
    use json::backup_file::{Method, Source};

    outcome
        .files()
        .map(|(record, disposition)| {
            let (method, source) = match disposition {
                FileDisposition::CacheOnly => (Method::CacheOnly, None),
                FileDisposition::Transferred { source, method } => {
                    let method = match TransferMethod::from(method) {
                        TransferMethod::Copy => Method::Copy,
                        TransferMethod::HardLink => Method::HardLink,
                    };
                    let source = match source {
                        FileSource::Backup => Source::Backup,
                        FileSource::Cache => Source::Cache,
                    };
                    (method, Some(source))
                }
            };
            json::BackupFile {
                path: record.path().to_owned(),
                blake3: record.blake3().to_string(),
                size: record.size(),
                method,
                source,
            }
        })
        .collect()
}

/// Formats an optional failure into a single-line un-truncated TSV `error` cell value.
pub(crate) fn error_summary_cell(error: Option<&anyhow::Error>) -> Cow<'static, str> {
    match error {
        Some(err) => Cow::Owned(format!("{err:#}")),
        None => Cow::Borrowed(""),
    }
}

/// Writes a transient stage completion notice in `Interactive` Console mode; silent in `Plain`.
pub(crate) fn write_stage_done(
    out: &mut impl Write,
    stage: Stage,
    mode: ConsoleMode,
) -> io::Result<()> {
    if mode != ConsoleMode::Interactive {
        return Ok(());
    }
    let message = match stage {
        Stage::Checksum => "All file checksums were computed successfully.",
        Stage::Cache => "All source files were cached successfully.",
        Stage::Verify => "All files passed content verification.",
        Stage::Transfer => "All files were transferred and verified successfully.",
    };
    writeln!(
        ConsoleWriter::new(out),
        "{}",
        OutputStyle::new().success(message)
    )
}

/// Renders `Size:` and `Actual Size:` lines for transfer summaries and per-file details.
pub(crate) fn write_transfer_sizes(
    out: &mut ConsoleWriter<'_>,
    total: u128,
    actual: u128,
    shared: u128,
    operation: Operation,
    style: &OutputStyle,
) -> io::Result<()> {
    writeln!(out, "Size: {}", size(total, style))?;
    write!(out, "Actual Size: {}", size(actual, style))?;
    if shared > 0 {
        let label = match operation {
            Operation::Create | Operation::CreateCacheOnly => "cached",
            Operation::Apply => "shared",
        };
        write!(
            out,
            " {}",
            style.muted(format!("({} {label})", binary(shared)))
        )?;
    }
    writeln!(out)
}

/// Renders one `File:` block in Console mode (with optional transfer size/method details).
pub(crate) fn write_file_record(
    out: &mut ConsoleWriter<'_>,
    record: &FileRecord,
    transfer: Option<(TransferMethod, Operation)>,
    style: &OutputStyle,
) -> io::Result<()> {
    writeln!(out, "File: {}", style.primary(text(record.path())))?;
    let mut fields = out.subwriter();
    writeln!(fields, "BLAKE3: {}", style.muted(record.blake3()))?;
    let total = u128::from(record.size());
    if let Some((method, operation)) = transfer {
        let shared = if method == TransferMethod::HardLink {
            total
        } else {
            0
        };
        write_transfer_sizes(&mut fields, total, total - shared, shared, operation, style)?;
        let method_label = match method {
            TransferMethod::Copy => "copy",
            TransferMethod::HardLink => "hard-link",
        };
        writeln!(fields, "Method: {method_label}")?;
    } else {
        writeln!(fields, "Size: {}", size(total, style))?;
    }
    Ok(())
}

/// Renders per-file `File:` blocks for a manifest when `--details` is enabled in Console mode.
pub(crate) fn write_manifest_details(
    out: &mut impl Write,
    manifest: &Manifest,
    mode: ConsoleMode,
) -> io::Result<()> {
    let style = mode.style();
    let mut console = ConsoleWriter::new(out);
    for record in manifest.files() {
        writeln!(console)?;
        write_file_record(&mut console, record, None, &style)?;
    }
    Ok(())
}

/// Renders the interactive hard-link disk-space guidance `Tip:` block.
pub(crate) fn write_hard_link_tip(
    out: &mut ConsoleWriter<'_>,
    shared: u128,
    operation: Operation,
    style: &OutputStyle,
) -> io::Result<()> {
    let (source, object, option) = match operation {
        Operation::Create | Operation::CreateCacheOnly => {
            ("the cache", "this backup", "when creating the backup")
        }
        Operation::Apply => (
            "their backup or cache sources",
            "these files",
            "when applying the backup",
        ),
    };
    let message = rich!(
        "{size} of files are hard-linked to {source} and use no additional disk space;
         copying or transferring {object}, or moving {object} to a location that cannot preserve
         those hard links, will require that space again; use `--mode copy` {option}
         to store independent copies.",
        size = binary(shared),
    );
    tip(out, &message, style)
}
