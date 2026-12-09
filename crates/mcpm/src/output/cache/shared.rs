//! Subtree-only shared output contracts, TSV writers, and Console renderers for `mcpm-tools cache`.

use std::{
    collections::BTreeMap,
    io::{self, Write},
};

use clap::ValueEnum;
use kacco::operations::cache::{ContentStatus, Entry, Metadata, MetadataState, TransferMethod};
use kacco_lib::local::{cache::mods::meta::CachedIdentification, mcmod::CachedModMeta};

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{
        ConsoleMode, StableLabel, ToJson, TsvColumn,
        shared::{mods::info as mods_info, source::model as source_model},
        tsv,
    },
};

/// Canonical 6-column schema shared by `cache list` and `cache info`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum CacheColumn {
    Blake3,
    File,
    Size,
    Sha256,
    Status,
    Metadatas,
}

impl CacheColumn {
    pub(crate) const ALL: [Self; 6] = [
        Self::Blake3,
        Self::File,
        Self::Size,
        Self::Sha256,
        Self::Status,
        Self::Metadatas,
    ];

    pub(crate) const fn letter(self) -> char {
        match self {
            Self::Blake3 => 'B',
            Self::File => 'F',
            Self::Size => 'S',
            Self::Sha256 => 'H',
            Self::Status => 'T',
            Self::Metadatas => 'M',
        }
    }
}

impl TsvColumn for CacheColumn {
    const ALL: &'static [Self] = &Self::ALL;

    fn name(self) -> &'static str {
        match self {
            Self::Blake3 => "blake3",
            Self::File => "file",
            Self::Size => "size",
            Self::Sha256 => "sha256",
            Self::Status => "status",
            Self::Metadatas => "metadatas",
        }
    }
}

impl StableLabel for TransferMethod {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::HardLink => "hard_link",
        }
    }
}

impl StableLabel for ContentStatus {
    fn stable_label(&self) -> &'static str {
        self.as_str()
    }
}

/// Stable JSON wire specifications shared across `mcpm-tools cache` subcommands.
pub(crate) mod json {
    use std::collections::BTreeMap;

    use crate::output::{
        json::JsonOutput,
        shared::{mods::meta as mods_meta, source::model as source_model},
    };

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Snapshot of one cached content object path, structural status, and size.
        pub(crate) struct ContentSnapshot {
            file: String,
            status: String,
            reason: Option<String>,
            size: Option<u64>,
        }

        /// Availability status and optional failure reason of a cached metadata file.
        pub(crate) struct MetadataState {
            status: String,
            reason: Option<String>,
        }

        /// Recursive loader mod metadata tree cached inside `meta`.
        pub(crate) struct CachedModMeta {
            loader: String,
            mods: [ModInfo {
                name: String,
                modid: String,
                version: String,
                dependencies: [mods_meta::json::Dependency],
            }],
            nested: [NestedModMeta {
                path: String,
                meta: CachedModMeta,
            }],
        }

        /// Stable JSON entry element shared by `cache list --json` and `cache info --json`.
        pub(crate) struct CacheEntry {
            blake3: String,
            file: String,
            size: Option<u64>,
            sha256: Option<String>,
            status: String,
            reason: Option<String>,
            metadata_names: [String],
            metadatas: Option<[#[serde(tag = "kind", rename_all = "snake_case")] enum MetadataItem {
                Meta {
                    name: String,
                    state: MetadataState,
                    identifications: BTreeMap<String, Option<CachedModMeta>>,
                },
                Ident {
                    name: String,
                    state: MetadataState,
                    matches: BTreeMap<String, source_model::json::FileMatch>,
                },
                Other {
                    name: String,
                },
            }]>,
        }
    }

    impl JsonOutput for CacheEntry {}
}

pub(crate) fn content_snapshot_to_json(entry: &Entry) -> json::ContentSnapshot {
    json::ContentSnapshot {
        file: entry.file.to_string_lossy().into_owned(),
        status: entry.status.stable_label().to_owned(),
        reason: entry.reason.clone(),
        size: entry.size,
    }
}

pub(crate) fn metadata_state_to_json(state: &MetadataState) -> json::MetadataState {
    json::MetadataState {
        status: state.status.stable_label().to_owned(),
        reason: state.reason.clone(),
    }
}

pub(crate) fn cached_mod_meta_to_json(meta: &CachedModMeta) -> json::CachedModMeta {
    json::CachedModMeta {
        loader: meta.loader.clone(),
        mods: meta
            .mods
            .iter()
            .map(|info| json::cached_mod_meta::ModInfo {
                name: info.name.clone(),
                modid: info.modid.clone(),
                version: info.version.clone(),
                dependencies: info.dependencies.iter().map(ToJson::to_json).collect(),
            })
            .collect(),
        nested: meta
            .nested
            .iter()
            .map(|child| json::cached_mod_meta::NestedModMeta {
                path: child.path.clone(),
                meta: cached_mod_meta_to_json(&child.meta),
            })
            .collect(),
    }
}

pub(crate) fn cache_entry_to_json(entry: &Entry, decoded_metadatas: bool) -> json::CacheEntry {
    use json::cache_entry::MetadataItem;

    json::CacheEntry {
        blake3: entry.id.to_string(),
        file: entry.file.to_string_lossy().into_owned(),
        size: entry.size,
        sha256: entry.sha256.clone(),
        status: entry.status.stable_label().to_owned(),
        reason: entry.reason.clone(),
        metadata_names: entry
            .metadatas
            .iter()
            .map(|metadata| metadata.name().to_owned())
            .collect(),
        metadatas: decoded_metadatas.then(|| {
            entry
                .metadatas
                .iter()
                .map(|metadata| match metadata {
                    Metadata::Meta(meta) => MetadataItem::Meta {
                        name: "meta".to_owned(),
                        state: metadata_state_to_json(&meta.state),
                        identifications: meta
                            .identifications
                            .iter()
                            .map(|(loader, item)| {
                                (loader.clone(), item.as_ref().map(cached_mod_meta_to_json))
                            })
                            .collect::<BTreeMap<_, _>>(),
                    },
                    Metadata::Ident(ident) => MetadataItem::Ident {
                        name: "ident".to_owned(),
                        state: metadata_state_to_json(&ident.state),
                        matches: ident
                            .matches
                            .iter()
                            .map(|(source, file)| (source.clone(), file.to_json()))
                            .collect::<BTreeMap<_, _>>(),
                    },
                    Metadata::Other(name) => MetadataItem::Other { name: name.clone() },
                })
                .collect()
        }),
    }
}

pub(crate) fn write_entry_tsv_header(
    out: &mut impl Write,
    enabled: bool,
    columns: &[CacheColumn],
) -> io::Result<()> {
    tsv::write_columns_header(out, enabled, columns)
}

pub(crate) fn write_entry_tsv_row(
    out: &mut impl Write,
    entry: &Entry,
    columns: &[CacheColumn],
) -> io::Result<()> {
    let blake3 = entry.id.to_string();
    let file = entry.file.to_string_lossy();
    let size = entry.size.map(|size| size.to_string()).unwrap_or_default();
    let sha256 = entry.sha256.as_deref().unwrap_or("");
    let status = entry.status.stable_label();
    let metadatas = entry
        .metadatas
        .iter()
        .map(Metadata::name)
        .collect::<Vec<_>>()
        .join(",");
    tsv::write_columns_row(out, columns, |column| match column {
        CacheColumn::Blake3 => blake3.as_str(),
        CacheColumn::File => file.as_ref(),
        CacheColumn::Size => size.as_str(),
        CacheColumn::Sha256 => sha256,
        CacheColumn::Status => status,
        CacheColumn::Metadatas => metadatas.as_str(),
    })
}

pub(crate) fn stderr_style_for(mode: ConsoleMode) -> OutputStyle {
    match mode {
        ConsoleMode::Interactive => OutputStyle::stderr(),
        ConsoleMode::Plain => OutputStyle::plain(),
    }
}

/// Writes the decorative single-column header only in `Interactive` mode when explicitly requested.
pub(crate) fn write_single_header(
    out: &mut impl Write,
    column: CacheColumn,
    explicit: bool,
    mode: ConsoleMode,
) -> io::Result<()> {
    if mode == ConsoleMode::Interactive && explicit {
        let style = mode.style();
        let mut out = ConsoleWriter::new(out);
        writeln!(out, "{}", style.muted(column.name()))?;
    }
    Ok(())
}

pub(crate) fn write_single_entry(
    out: &mut ConsoleWriter<'_>,
    entry: &Entry,
    column: CacheColumn,
    mode: ConsoleMode,
) -> io::Result<()> {
    let style = mode.style();
    match column {
        CacheColumn::Blake3 => writeln!(out, "{}", style.primary(entry.id))?,
        CacheColumn::File => writeln!(out, "{}", style.muted(text(&entry.file.to_string_lossy())))?,
        CacheColumn::Size => writeln!(
            out,
            "{}",
            entry.size.map(|size| size.to_string()).unwrap_or_default()
        )?,
        CacheColumn::Sha256 => writeln!(
            out,
            "{}",
            style.muted(entry.sha256.as_deref().unwrap_or(""))
        )?,
        CacheColumn::Status => writeln!(out, "{}", entry.status.stable_label())?,
        CacheColumn::Metadatas => write_metadatas(out, entry, &style)?,
    }
    Ok(())
}

pub(crate) fn write_entry_console(
    out: &mut ConsoleWriter<'_>,
    entry: &Entry,
    columns: &[CacheColumn],
    mode: ConsoleMode,
) -> io::Result<()> {
    let style = mode.style();
    for column in columns {
        match column {
            CacheColumn::Blake3 => writeln!(
                out,
                "{}{}",
                style.muted("BLAKE3: "),
                style.primary(entry.id)
            )?,
            CacheColumn::File => writeln!(
                out,
                "{}",
                style.muted(format!("File: {}", text(&entry.file.to_string_lossy())))
            )?,
            CacheColumn::Size => writeln!(
                out,
                "{}",
                style.muted(format!(
                    "Size: {}",
                    entry
                        .size
                        .map(|size| format!("{size} bytes"))
                        .unwrap_or_else(|| "unavailable".into())
                ))
            )?,
            CacheColumn::Sha256 => writeln!(
                out,
                "{}",
                style.muted(format!(
                    "SHA-256: {}",
                    entry.sha256.as_deref().unwrap_or("unavailable")
                ))
            )?,
            CacheColumn::Status => {
                let status = if entry.status == ContentStatus::Available {
                    style.success(entry.status.stable_label())
                } else {
                    style.warning(entry.status.stable_label())
                };
                writeln!(out, "{}{status}", style.muted("Status: "))?;
                if let Some(reason) = &entry.reason {
                    writeln!(out, "{}", style.muted(format!("Reason: {}", text(reason))))?;
                }
            }
            CacheColumn::Metadatas => {
                writeln!(
                    out,
                    "{}",
                    style.muted(format!("Metadatas: {}", entry.metadatas.len()))
                )?;
                write_metadatas(out, entry, &style)?;
            }
        }
    }
    Ok(())
}

fn write_metadatas(
    out: &mut ConsoleWriter<'_>,
    entry: &Entry,
    style: &OutputStyle,
) -> io::Result<()> {
    let mut out = out.subwriter();
    for metadata in &entry.metadatas {
        writeln!(out, "{}", style.secondary(metadata.name()))?;
        let mut details = out.subwriter();
        match metadata {
            Metadata::Meta(meta) => {
                writeln!(details, "{}", meta.state.status.stable_label())?;
                if let Some(reason) = &meta.state.reason {
                    writeln!(details, "{}", style.muted(text(reason)))?;
                }
                for (loader, result) in &meta.identifications {
                    let cached = match result {
                        Some(meta) => CachedIdentification::Recognized(meta),
                        None => CachedIdentification::Unrecognized,
                    };
                    mods_info::write_meta_styled(
                        &mut details,
                        &entry.file,
                        mods_info::View::cached(loader, cached),
                        style,
                    )?;
                }
            }
            Metadata::Ident(info) => {
                writeln!(details, "{}", info.state.status.stable_label())?;
                if let Some(reason) = &info.state.reason {
                    writeln!(details, "{}", style.muted(text(reason)))?;
                }
                for (source, file) in &info.matches {
                    writeln!(details)?;
                    source_model::write_file_match_console(
                        &mut details,
                        source,
                        Some(file),
                        true,
                        true,
                        style,
                    )?;
                }
            }
            Metadata::Other(_) => writeln!(details, "{}", style.muted("present"))?,
        }
    }
    Ok(())
}
