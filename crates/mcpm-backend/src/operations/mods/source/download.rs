//! Host-side Mod source download and server installation over provider-agnostic `Source` interfaces.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
};

use anyhow::{Context, Result, anyhow, ensure};
use mcpm_exec::{
    error::{CombinedError, PortableError},
    operation::{Operation, StreamSender, StreamingOutput},
};
use mcpm_lib::{
    download::{
        self, Downloader, LocalDownloadError,
        sources::{OfficialEndpoints, OfficialSource},
    },
    source::{FileId, FileQuery, FileRef, ProjectFile, Source, SourceId, validate_safe_filename},
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::{OnceCell, watch};

use super::{Configuration, build_source_with_config, server};

const VERSION_PAGE_LIMIT: u32 = 100;

/// Resolves remote Mod files across ordered sources and downloads verified archives on the Host.
pub struct Download;

impl Operation for Download {
    const ID: &'static str = "mod.source.download";
    type Input = Input;
    type Output = StreamingOutput<Event>;

    async fn run(input: Input) -> Result<Self::Output> {
        let backend_config = crate::config::current();
        let needs_sources = input
            .items
            .iter()
            .any(|item| matches!(item, DownloadItem::Spec(_)));
        let planned_sources = if needs_sources || !input.sources.is_empty() {
            plan_sources(input.sources)?
        } else {
            Vec::new()
        };
        validate_items(&input.items, &planned_sources)?;
        let item_count = input.items.len();
        let (destination, query) = tokio::task::spawn_blocking(move || {
            resolve_target(input.target, item_count, input.query)
        })
        .await??;
        let downloader = build_downloader(&backend_config)?;
        let items = input.items;
        let overwrite = input.overwrite;

        Ok(StreamingOutput::new(move |sender| async move {
            run_downloads(
                planned_sources,
                items,
                query,
                destination,
                overwrite,
                &downloader,
                &backend_config.sources,
                &sender,
            )
            .await
        }))
    }
}

/// Request payload for `mod.source.download` (shared by `mods source download` and `mods install`).
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub sources: Vec<Configuration>,
    pub items: Vec<DownloadItem>,
    pub query: FileQuery,
    pub target: Target,
    #[serde(default)]
    pub overwrite: bool,
}

/// One requested download: either an unresolved target spec or a pre-resolved publication.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DownloadItem {
    /// Target specification to resolve through configured sources.
    Spec(DownloadSpec),
    /// Publication already resolved (for example, selected interactively from ambiguous matches).
    Resolved {
        input: String,
        project_name: Option<String>,
        file: Box<ProjectFile>,
    },
}

/// Target path resolution policy on the execution Host.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Target {
    /// Download a single item into an explicit output file path, optionally using server defaults.
    File {
        output_file: PathBuf,
        server: Option<server::Context>,
    },
    /// Download into an explicit directory, optionally applying registered server defaults.
    Directory {
        output_dir: PathBuf,
        server: Option<server::Context>,
    },
    /// Install directly into a registered modded server's `mods/` directory using its loader.
    ServerMods {
        server: PathBuf,
        default_version: bool,
        /// Optional custom filename inside `mods/` (requires exactly one item).
        #[serde(default)]
        filename: Option<String>,
    },
}

/// Mutually exclusive file selection channel within a project.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileSelector {
    /// Download the newest publication matching active compatibility filters.
    #[default]
    Latest,
    /// Match an exact author-declared mod version within active compatibility filters.
    Version(String),
    /// Fetch a specific publication by platform file ID without compatibility filtering.
    FileId(String),
}

/// Parsed `[<source>:]<project>[@<version> | @file:<file_id>]` target specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DownloadSpec {
    pub raw: String,
    pub source: Option<String>,
    pub project: String,
    #[serde(default)]
    pub selector: FileSelector,
}

impl DownloadSpec {
    /// Validates every segment of a deserialized or constructed specification.
    pub fn validate(&self) -> Result<(), DownloadSpecError> {
        if let Some(source) = &self.source
            && !Configuration::is_known_source_id(source)
        {
            return Err(DownloadSpecError::UnknownSource {
                name: source.clone(),
            });
        }
        validate_segment(&self.project, "project")?;
        match &self.selector {
            FileSelector::Latest => {}
            FileSelector::Version(version) => validate_version(version)?,
            FileSelector::FileId(file_id) => validate_segment(file_id, "file ID")?,
        }
        Ok(())
    }
}

impl FromStr for DownloadSpec {
    type Err = DownloadSpecError;

    fn from_str(input: &str) -> std::result::Result<Self, Self::Err> {
        if input.is_empty() {
            return Err(DownloadSpecError::Empty);
        }
        let (target_part, selector_part) = match input.split_once('@') {
            Some((left, right)) => (left, Some(right)),
            None => (input, None),
        };
        let (source, project) = match target_part.split_once(':') {
            Some((source, project)) => (Some(source.to_owned()), project.to_owned()),
            None => (None, target_part.to_owned()),
        };
        let selector = match selector_part {
            None => FileSelector::Latest,
            Some(rest) => {
                if let Some(file_id) = rest.strip_prefix("file:") {
                    FileSelector::FileId(file_id.to_owned())
                } else {
                    if rest.contains(':') || rest.contains('@') {
                        return Err(DownloadSpecError::InvalidSegment {
                            label: "mod version",
                            value: rest.to_owned(),
                        });
                    }
                    FileSelector::Version(rest.to_owned())
                }
            }
        };
        let spec = Self {
            raw: input.to_owned(),
            source,
            project,
            selector,
        };
        spec.validate()?;
        Ok(spec)
    }
}

/// Validation errors for `[<source>:]<project>[@<version> | @file:<file_id>]` specifications.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DownloadSpecError {
    #[error("download target cannot be empty")]
    Empty,
    #[error("unknown source {name:?}; expected modrinth or curseforge")]
    UnknownSource { name: String },
    #[error("invalid {label} {value:?}")]
    InvalidSegment { label: &'static str, value: String },
}

/// Verified downloaded archive metadata emitted once per completed item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadedRecord {
    pub input: String,
    pub source: SourceId,
    pub reference: FileRef,
    pub project_name: Option<String>,
    pub name: String,
    pub version: Option<String>,
    pub filename: String,
    pub size: u64,
    pub path: PathBuf,
}

/// Streaming download events for CLI progress, ambiguity handling, and result presentation.
#[derive(Debug, Serialize, Deserialize)]
pub enum Event {
    Prepared {
        destination: PathBuf,
        total: usize,
    },
    Resolving {
        index: usize,
        input: String,
        source: String,
    },
    TransferStarted {
        index: usize,
        source: String,
        filename: String,
        total: Option<u64>,
    },
    TransferProgress {
        index: usize,
        received: u64,
        total: Option<u64>,
    },
    Verifying {
        index: usize,
        filename: String,
    },
    ItemCompleted {
        index: usize,
        record: DownloadedRecord,
    },
    Ambiguous {
        index: usize,
        input: String,
        source: SourceId,
        project_name: Option<String>,
        version: String,
        candidates: Vec<ProjectFile>,
    },
    ItemFailed {
        index: usize,
        input: String,
        error: PortableError,
    },
    Done {
        succeeded: usize,
        failed: usize,
        ambiguous: usize,
    },
}

struct PlannedSource {
    id: SourceId,
    configuration: Configuration,
    client: OnceCell<Box<dyn Source>>,
}

impl PlannedSource {
    async fn client(
        &self,
        http_config: &mcpm_lib::source::SourcesHttpConfig,
    ) -> Result<&dyn Source> {
        let client = self
            .client
            .get_or_try_init(|| async { build_source_with_config(&self.configuration, http_config) })
            .await?;
        Ok(client.as_ref())
    }
}

fn validate_segment(value: &str, label: &'static str) -> std::result::Result<(), DownloadSpecError> {
    let valid = !value.is_empty()
        && value != "."
        && value != ".."
        && !value.chars().any(|ch| {
            ch.is_whitespace()
                || ch.is_control()
                || matches!(ch, '/' | '\\' | '?' | '#' | ':' | '@')
        });
    if !valid {
        return Err(DownloadSpecError::InvalidSegment {
            label,
            value: value.to_owned(),
        });
    }
    Ok(())
}

fn validate_version(value: &str) -> std::result::Result<(), DownloadSpecError> {
    let valid = !value.is_empty() && !value.chars().any(|ch| ch.is_control());
    if !valid {
        return Err(DownloadSpecError::InvalidSegment {
            label: "mod version",
            value: value.to_owned(),
        });
    }
    Ok(())
}

fn plan_sources(configurations: Vec<Configuration>) -> Result<Vec<PlannedSource>> {
    ensure!(!configurations.is_empty(), "select at least one source");
    let mut seen = HashSet::new();
    let mut planned = Vec::with_capacity(configurations.len());
    for configuration in configurations {
        let description = configuration.describe()?;
        ensure!(
            seen.insert(description.id.0.clone()),
            "select each source only once"
        );
        planned.push(PlannedSource {
            id: description.id,
            configuration,
            client: OnceCell::new(),
        });
    }
    Ok(planned)
}

fn validate_items(items: &[DownloadItem], sources: &[PlannedSource]) -> Result<()> {
    ensure!(
        !items.is_empty(),
        "provide at least one project ID or slug to download"
    );
    for item in items {
        if let DownloadItem::Spec(spec) = item {
            spec.validate()?;
            if let Some(source) = &spec.source {
                ensure!(
                    sources.iter().any(|candidate| candidate.id.0 == *source),
                    "target {:?} specifies source {:?}, which is not in the selected sources",
                    spec.raw,
                    source
                );
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ResolvedDestination {
    File(PathBuf),
    Directory(PathBuf),
}

impl ResolvedDestination {
    fn path(&self) -> &Path {
        match self {
            Self::File(path) | Self::Directory(path) => path,
        }
    }
}

fn resolve_target(
    target: Target,
    item_count: usize,
    mut query: FileQuery,
) -> Result<(ResolvedDestination, FileQuery)> {
    let destination = match target {
        Target::File {
            output_file,
            server,
        } => {
            ensure!(
                item_count == 1,
                "downloading to a single output file requires exactly one target"
            );
            if let Some(context) = server {
                context.apply(&mut query.game_versions, &mut query.loaders)?;
            }
            ensure_output_file(&output_file)?;
            ResolvedDestination::File(output_file)
        }
        Target::Directory { output_dir, server } => {
            if let Some(context) = server {
                context.apply(&mut query.game_versions, &mut query.loaders)?;
            }
            ensure_output_dir(&output_dir)?;
            ResolvedDestination::Directory(output_dir)
        }
        Target::ServerMods {
            server,
            default_version,
            filename,
        } => {
            if let Some(name) = &filename {
                ensure!(
                    item_count == 1,
                    "installing to a custom filename requires exactly one target"
                );
                validate_safe_filename(name)?;
            }
            let (server, loader) = server::load_modded_server(server)?;
            let mods = server
                .mods()
                .with_context(|| format!("server {:?} has no mod directory", server.path()))?;
            query.loaders = vec![loader.loader.instance().source_loader_id().to_owned()];
            if default_version && query.game_versions.is_empty() {
                query
                    .game_versions
                    .push(server.metadata().minecraft_version.clone());
            }
            let dir = mods.directory().path().to_path_buf();
            ensure_output_dir(&dir)?;
            match filename {
                Some(name) => {
                    let output_file = dir.join(name);
                    ensure_output_file(&output_file)?;
                    ResolvedDestination::File(output_file)
                }
                None => ResolvedDestination::Directory(dir),
            }
        }
    };
    query.version = None;
    query.offset = 0;
    query.limit = 1;
    Ok((destination, query))
}

fn ensure_output_file(path: &Path) -> Result<()> {
    let raw = path.as_os_str().as_encoded_bytes();
    let ends_like_dir = raw.ends_with(b"/")
        || raw.ends_with(b"\\")
        || raw.ends_with(b"/.")
        || raw.ends_with(b"\\.");
    ensure!(
        !raw.is_empty() && !ends_like_dir && path.file_name().is_some(),
        "download output path must name a file: {path:?}"
    );
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            ensure!(
                !metadata.is_dir(),
                "download output path is a directory: {path:?}"
            );
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to inspect download output path {path:?}"));
        }
    }
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        ensure_output_dir(parent)?;
    }
    Ok(())
}

fn ensure_output_dir(path: &Path) -> Result<()> {
    ensure!(
        !path.as_os_str().is_empty(),
        "download output directory cannot be empty"
    );
    match fs::metadata(path) {
        Ok(metadata) => {
            ensure!(
                metadata.is_dir(),
                "download output path is not a directory: {path:?}"
            );
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => fs::create_dir_all(path)
            .with_context(|| format!("failed to create download directory {path:?}")),
        Err(error) => {
            Err(error).with_context(|| format!("failed to inspect download directory {path:?}"))
        }
    }
}

fn build_downloader(backend_config: &crate::config::BackendConfig) -> Result<Downloader> {
    let options = backend_config
        .download_config(&crate::config::DownloadOverrides::default())?
        .options();
    Downloader::with_metadata(
        vec![Arc::new(OfficialSource::default())],
        options,
        Some(backend_config.sources.effective_user_agent()),
        OfficialEndpoints::default(),
    )
}

#[allow(clippy::too_many_arguments)]
async fn run_downloads(
    sources: Vec<PlannedSource>,
    items: Vec<DownloadItem>,
    query: FileQuery,
    destination: ResolvedDestination,
    overwrite: bool,
    downloader: &Downloader,
    http_config: &mcpm_lib::source::SourcesHttpConfig,
    sender: &StreamSender<Event>,
) -> Result<()> {
    sender
        .send(Event::Prepared {
            destination: destination.path().to_path_buf(),
            total: items.len(),
        })
        .await?;

    let mut claimed_filenames = HashSet::new();
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let mut ambiguous = 0usize;

    for (index, item) in items.into_iter().enumerate() {
        sender.checkpoint()?;
        let outcome = match item {
            DownloadItem::Spec(spec) => {
                let candidates: Vec<&PlannedSource> = match &spec.source {
                    Some(explicit) => sources
                        .iter()
                        .filter(|source| source.id.0 == *explicit)
                        .collect(),
                    None => sources.iter().collect(),
                };
                download_spec_item(
                    index,
                    &spec,
                    &candidates,
                    &query,
                    &destination,
                    overwrite,
                    &mut claimed_filenames,
                    downloader,
                    http_config,
                    sender,
                )
                .await
                .map_err(|error| (spec.raw, error))
            }
            DownloadItem::Resolved {
                input,
                project_name,
                file,
            } => transfer_resolved_file(
                index,
                &input,
                project_name,
                *file,
                &destination,
                overwrite,
                &mut claimed_filenames,
                downloader,
                sender,
            )
            .await
            .map(ItemOutcome::Completed)
            .map_err(|failure| {
                let error = failure
                    .into_error()
                    .context(format!("failed to download {input:?}"));
                (input, error)
            }),
        };

        match outcome {
            Ok(ItemOutcome::Completed(record)) => {
                succeeded += 1;
                sender.send(Event::ItemCompleted { index, record }).await?;
            }
            Ok(ItemOutcome::Ambiguous {
                input,
                source,
                project_name,
                version,
                candidates,
            }) => {
                ambiguous += 1;
                sender
                    .send(Event::Ambiguous {
                        index,
                        input,
                        source,
                        project_name,
                        version,
                        candidates,
                    })
                    .await?;
            }
            Err((input, error)) => {
                failed += 1;
                sender
                    .send(Event::ItemFailed {
                        index,
                        input,
                        error: PortableError::from(error),
                    })
                    .await?;
            }
        }
    }

    sender
        .send(Event::Done {
            succeeded,
            failed,
            ambiguous,
        })
        .await?;
    Ok(())
}

#[derive(Debug)]
enum ItemOutcome {
    Completed(DownloadedRecord),
    Ambiguous {
        input: String,
        source: SourceId,
        project_name: Option<String>,
        version: String,
        candidates: Vec<ProjectFile>,
    },
}

#[allow(clippy::too_many_arguments)]
async fn download_spec_item(
    index: usize,
    item: &DownloadSpec,
    candidates: &[&PlannedSource],
    query: &FileQuery,
    destination: &ResolvedDestination,
    overwrite: bool,
    claimed_filenames: &mut HashSet<String>,
    downloader: &Downloader,
    http_config: &mcpm_lib::source::SourcesHttpConfig,
    sender: &StreamSender<Event>,
) -> Result<ItemOutcome> {
    let mut errors = Vec::new();
    for planned in candidates {
        sender.checkpoint()?;
        sender
            .send(Event::Resolving {
                index,
                input: item.raw.clone(),
                source: planned.id.0.clone(),
            })
            .await?;
        let source = match planned.client(http_config).await {
            Ok(client) => client,
            Err(error) => {
                errors.push(
                    error.context(format!("source {:?} failed for {:?}", planned.id.0, item.raw)),
                );
                continue;
            }
        };
        match resolve_and_transfer(
            index,
            item,
            source,
            query,
            destination,
            overwrite,
            claimed_filenames,
            downloader,
            sender,
        )
        .await
        {
            Ok(outcome) => return Ok(outcome),
            Err(TransferFailure::Local(error)) => {
                return Err(error.context(format!(
                    "failed to download {:?} from {:?}",
                    item.raw, planned.id.0
                )));
            }
            Err(TransferFailure::Source(error)) => {
                errors.push(
                    error.context(format!("source {:?} failed for {:?}", planned.id.0, item.raw)),
                );
            }
        }
    }
    Err(combine_source_errors(&item.raw, errors))
}

#[allow(clippy::too_many_arguments)]
async fn resolve_and_transfer(
    index: usize,
    item: &DownloadSpec,
    source: &dyn Source,
    query: &FileQuery,
    destination: &ResolvedDestination,
    overwrite: bool,
    claimed_filenames: &mut HashSet<String>,
    downloader: &Downloader,
    sender: &StreamSender<Event>,
) -> std::result::Result<ItemOutcome, TransferFailure> {
    let resolved = source
        .resolve_project_summary(&item.project)
        .await
        .map_err(TransferFailure::Source)?;
    let lookup = lookup_files(source, &resolved.reference, item, query)
        .await
        .map_err(TransferFailure::Source)?;
    let project_name = match resolved.name {
        Some(name) => Some(name),
        None => match source.get_project_info(&resolved.reference).await {
            Ok(info) => Some(info.name),
            Err(error) => {
                tracing::debug!(
                    source = %source.id().0,
                    project = %resolved.reference.id.0,
                    error = %format!("{error:#}"),
                    "Skipping optional project name lookup after file resolution"
                );
                None
            }
        },
    };
    match lookup {
        FileLookup::Ambiguous {
            version,
            candidates,
        } => Ok(ItemOutcome::Ambiguous {
            input: item.raw.clone(),
            source: source.id().clone(),
            project_name,
            version,
            candidates,
        }),
        FileLookup::Single(file) => transfer_resolved_file(
            index,
            &item.raw,
            project_name,
            file,
            destination,
            overwrite,
            claimed_filenames,
            downloader,
            sender,
        )
        .await
        .map(ItemOutcome::Completed),
    }
}

#[allow(clippy::too_many_arguments)]
async fn transfer_resolved_file(
    index: usize,
    input: &str,
    project_name: Option<String>,
    file: ProjectFile,
    destination: &ResolvedDestination,
    overwrite: bool,
    claimed_filenames: &mut HashSet<String>,
    downloader: &Downloader,
    sender: &StreamSender<Event>,
) -> std::result::Result<DownloadedRecord, TransferFailure> {
    let request = file
        .download_request()
        .map_err(TransferFailure::Source)?;

    let (filename, target_path, track_filename) = match destination {
        ResolvedDestination::Directory(output_dir) => {
            let filename = file
                .safe_filename()
                .map_err(|error| TransferFailure::Source(error.into()))?
                .to_owned();
            if claimed_filenames.contains(&filename) {
                return Err(TransferFailure::Local(anyhow!(
                    "duplicate destination filename {filename:?} within the same download batch"
                )));
            }
            (filename.clone(), output_dir.join(&filename), Some(filename))
        }
        ResolvedDestination::File(output_file) => {
            let filename = output_file
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| file.filename.clone());
            (filename, output_file.clone(), None)
        }
    };

    sender
        .send(Event::TransferStarted {
            index,
            source: file.reference.project.source.0.clone(),
            filename: filename.clone(),
            total: request.size(),
        })
        .await
        .map_err(|error| TransferFailure::Local(error.into()))?;

    let outcome = transfer_with_progress(
        index,
        &filename,
        downloader,
        &request,
        &target_path,
        overwrite,
        sender,
    )
    .await?;

    if let Some(claimed) = track_filename {
        claimed_filenames.insert(claimed);
    }
    Ok(DownloadedRecord {
        input: input.to_owned(),
        source: file.reference.project.source.clone(),
        reference: file.reference,
        project_name,
        name: file.name,
        version: file.version,
        filename,
        size: outcome.size,
        path: outcome.destination,
    })
}

enum FileLookup {
    Single(ProjectFile),
    Ambiguous {
        version: String,
        candidates: Vec<ProjectFile>,
    },
}

async fn lookup_files(
    source: &dyn Source,
    project: &mcpm_lib::source::ProjectRef,
    item: &DownloadSpec,
    query: &FileQuery,
) -> Result<FileLookup> {
    match &item.selector {
        FileSelector::Latest => {
            let mut latest_query = query.clone();
            latest_query.version = None;
            latest_query.offset = 0;
            latest_query.limit = 1;
            let page = source.list_files(project, &latest_query).await?;
            let file = page.files.into_iter().next().ok_or_else(|| {
                anyhow!(
                    "no matching file found for project {:?} on {}",
                    item.project,
                    source.id().0
                )
            })?;
            Ok(FileLookup::Single(file))
        }
        FileSelector::Version(version) => {
            let mut matches = Vec::new();
            let mut offset = 0u64;
            loop {
                let mut version_query = query.clone();
                version_query.version = Some(version.clone());
                version_query.offset = offset;
                version_query.limit = VERSION_PAGE_LIMIT;
                let page = source.list_files(project, &version_query).await?;
                let count = page.files.len() as u64;
                matches.extend(page.files);
                if count < u64::from(VERSION_PAGE_LIMIT)
                    || page.total.is_some_and(|total| offset + count >= total)
                {
                    break;
                }
                offset = offset
                    .checked_add(count)
                    .context("mod version listing offset overflow")?;
            }
            match matches.len() {
                0 => Err(anyhow!(
                    "no matching file found for project {:?} version {:?} on {}",
                    item.project,
                    version,
                    source.id().0
                )),
                1 => Ok(FileLookup::Single(matches.remove(0))),
                _ => Ok(FileLookup::Ambiguous {
                    version: version.clone(),
                    candidates: matches,
                }),
            }
        }
        FileSelector::FileId(file_id) => {
            let file = source
                .get_file(&FileRef {
                    project: project.clone(),
                    id: FileId(file_id.clone()),
                })
                .await
                .with_context(|| format!("failed to fetch file {file_id:?}"))?;
            Ok(FileLookup::Single(file))
        }
    }
}

#[derive(Clone)]
enum TransferNotice {
    Bytes { received: u64, total: Option<u64> },
    Verifying,
}

async fn transfer_with_progress(
    index: usize,
    filename: &str,
    downloader: &Downloader,
    request: &download::DownloadRequest,
    destination: &Path,
    overwrite: bool,
    sender: &StreamSender<Event>,
) -> std::result::Result<download::DownloadOutcome, TransferFailure> {
    let (updates, mut receiver) = watch::channel::<Option<TransferNotice>>(None);
    let checkpoint = sender.clone();
    let observe = move |event: download::Event<'_>| {
        checkpoint.checkpoint()?;
        match event {
            download::Event::Bytes { received, total } => {
                updates.send_replace(Some(TransferNotice::Bytes { received, total }));
            }
            download::Event::Verifying => {
                updates.send_replace(Some(TransferNotice::Verifying));
            }
            download::Event::AttemptStarted { .. }
            | download::Event::AttemptFailed { .. }
            | download::Event::Completed { .. } => {}
        }
        Ok(())
    };

    let future = downloader.download_to_with_options(request, destination, overwrite, &observe);
    tokio::pin!(future);
    let result = loop {
        tokio::select! {
            outcome = &mut future => break outcome,
            changed = receiver.changed() => {
                if changed.is_err() {
                    continue;
                }
                let notice = receiver.borrow_and_update().clone();
                if let Some(notice) = notice {
                    let event = match notice {
                        TransferNotice::Bytes { received, total } => Event::TransferProgress {
                            index,
                            received,
                            total,
                        },
                        TransferNotice::Verifying => Event::Verifying {
                            index,
                            filename: filename.to_owned(),
                        },
                    };
                    sender
                        .send(event)
                        .await
                        .map_err(|error| TransferFailure::Local(error.into()))?;
                }
            }
        }
    };

    match result {
        Ok(outcome) => Ok(outcome),
        Err(error) => {
            if mcpm_exec::error::contains::<LocalDownloadError>(error.as_ref()) {
                Err(TransferFailure::Local(error))
            } else {
                Err(TransferFailure::Source(error))
            }
        }
    }
}

fn combine_source_errors(input: &str, errors: Vec<anyhow::Error>) -> anyhow::Error {
    let mut errors = errors.into_iter();
    let Some(first) = errors.next() else {
        return anyhow!("no candidate source available for {input:?}");
    };
    let combined = if let Some(second) = errors.next() {
        let mut combined = CombinedError::new(first, second);
        for error in errors {
            combined.push(error);
        }
        anyhow::Error::new(combined)
    } else {
        first
    };
    combined.context(format!("failed to download {input:?}"))
}

enum TransferFailure {
    Source(anyhow::Error),
    Local(anyhow::Error),
}

impl TransferFailure {
    fn into_error(self) -> anyhow::Error {
        match self {
            Self::Source(error) | Self::Local(error) => error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use mcpm_lib::{
        download::DownloadOptions,
        local::{
            loader::LoaderKind,
            mc::server::{MinecraftServerMetadata, SERVER_METADATA_VERSION, ServerLoader},
        },
        source::{
            FilePage, Project, ProjectInfo, ProjectRef, ResolvedProject, SearchPage, SearchQuery,
        },
    };

    #[test]
    fn download_spec_parses_latest_version_and_file_id_and_rejects_invalid_inputs() {
        let plain: DownloadSpec = "sodium".parse().unwrap();
        assert_eq!(plain.source, None);
        assert_eq!(plain.project, "sodium");
        assert_eq!(plain.selector, FileSelector::Latest);

        let versioned: DownloadSpec = "sodium@mc1.21.1-0.6.0+fabric".parse().unwrap();
        assert_eq!(versioned.source, None);
        assert_eq!(versioned.project, "sodium");
        assert_eq!(
            versioned.selector,
            FileSelector::Version("mc1.21.1-0.6.0+fabric".into())
        );

        let file_pinned: DownloadSpec = "sodium@file:yaoBL9D9".parse().unwrap();
        assert_eq!(file_pinned.source, None);
        assert_eq!(file_pinned.project, "sodium");
        assert_eq!(file_pinned.selector, FileSelector::FileId("yaoBL9D9".into()));

        let qualified: DownloadSpec = "curseforge:238222@file:5846710".parse().unwrap();
        assert_eq!(qualified.source.as_deref(), Some("curseforge"));
        assert_eq!(qualified.project, "238222");
        assert_eq!(qualified.selector, FileSelector::FileId("5846710".into()));

        let qualified_ver: DownloadSpec = "modrinth:sodium@0.6.0".parse().unwrap();
        assert_eq!(qualified_ver.source.as_deref(), Some("modrinth"));
        assert_eq!(qualified_ver.project, "sodium");
        assert_eq!(
            qualified_ver.selector,
            FileSelector::Version("0.6.0".into())
        );

        for invalid in [
            "",
            ":sodium",
            "unknown:sodium",
            "modrinth:",
            "sodium@",
            "sodium@file:",
            "sodium@files:yaoBL9D9",
            "@0.6.0",
            "../evil",
            "modrinth:a/b",
            "modrinth:sodium@file:a:b",
            "modrinth:sodium@0.6.0@file:yaoBL9D9",
            "sodium with space",
        ] {
            assert!(
                invalid.parse::<DownloadSpec>().is_err(),
                "expected {invalid:?} to fail parsing"
            );
        }
    }

    #[test]
    fn validate_items_rejects_source_outside_selected_sources() {
        let sources = plan_sources(vec![Configuration::from("modrinth")]).unwrap();
        let items = vec![DownloadItem::Spec("curseforge:238222".parse().unwrap())];
        assert!(validate_items(&items, &sources).is_err());

        let dup = plan_sources(vec![
            Configuration::from("modrinth"),
            Configuration::from("modrinth"),
        ]);
        assert!(dup.is_err());
    }

    #[test]
    fn target_resolution_validates_file_directory_and_server_mods_modes() {
        let vanilla = tempfile::tempdir().unwrap();
        mcpm_lib::local::mc::server::MinecraftServer::create(
            vanilla.path(),
            MinecraftServerMetadata {
                version: SERVER_METADATA_VERSION,
                minecraft_version: "1.21.1".into(),
                loader: ServerLoader::Vanilla,
            },
        )
        .unwrap();
        let err = resolve_target(
            Target::ServerMods {
                server: vanilla.path().to_path_buf(),
                default_version: true,
                filename: None,
            },
            1,
            FileQuery::default(),
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("Vanilla"));

        let fabric = tempfile::tempdir().unwrap();
        mcpm_lib::local::mc::server::MinecraftServer::create(
            fabric.path(),
            MinecraftServerMetadata {
                version: SERVER_METADATA_VERSION,
                minecraft_version: "1.21.1".into(),
                loader: ServerLoader::Known {
                    kind: LoaderKind::Fabric,
                    version: "0.16.10".into(),
                },
            },
        )
        .unwrap();
        let (dest, query) = resolve_target(
            Target::ServerMods {
                server: fabric.path().to_path_buf(),
                default_version: true,
                filename: None,
            },
            2,
            FileQuery::default(),
        )
        .unwrap();
        assert_eq!(dest, ResolvedDestination::Directory(fabric.path().join("mods")));
        assert!(fabric.path().join("mods").is_dir());
        assert_eq!(query.loaders, vec!["fabric"]);
        assert_eq!(query.game_versions, vec!["1.21.1"]);

        // --all-versions relaxes game_versions while keeping the server's declared loader.
        let (dest, query) = resolve_target(
            Target::ServerMods {
                server: fabric.path().to_path_buf(),
                default_version: false,
                filename: Some("custom-sodium.jar".into()),
            },
            1,
            FileQuery::default(),
        )
        .unwrap();
        assert_eq!(
            dest,
            ResolvedDestination::File(fabric.path().join("mods/custom-sodium.jar"))
        );
        assert_eq!(query.loaders, vec!["fabric"]);
        assert!(query.game_versions.is_empty());

        assert!(
            resolve_target(
                Target::ServerMods {
                    server: fabric.path().to_path_buf(),
                    default_version: true,
                    filename: Some("custom.jar".into()),
                },
                2,
                FileQuery::default(),
            )
            .is_err()
        );
        assert!(
            resolve_target(
                Target::ServerMods {
                    server: fabric.path().to_path_buf(),
                    default_version: true,
                    filename: Some("../escape.jar".into()),
                },
                1,
                FileQuery::default(),
            )
            .is_err()
        );

        let out_root = tempfile::tempdir().unwrap();
        let nested_file = out_root.path().join("nested/mod.jar");
        let (dest, _) = resolve_target(
            Target::File {
                output_file: nested_file.clone(),
                server: None,
            },
            1,
            FileQuery::default(),
        )
        .unwrap();
        assert_eq!(dest, ResolvedDestination::File(nested_file));
        assert!(out_root.path().join("nested").is_dir());

        assert!(
            resolve_target(
                Target::File {
                    output_file: out_root.path().join("one.jar"),
                    server: None,
                },
                2,
                FileQuery::default(),
            )
            .is_err()
        );
        assert!(
            resolve_target(
                Target::File {
                    output_file: out_root.path().join("nested"),
                    server: None,
                },
                1,
                FileQuery::default(),
            )
            .is_err()
        );
        assert!(
            resolve_target(
                Target::File {
                    output_file: PathBuf::from(format!(
                        "{}/",
                        out_root.path().join("dir-like").display()
                    )),
                    server: None,
                },
                1,
                FileQuery::default(),
            )
            .is_err()
        );
        assert!(
            resolve_target(
                Target::Directory {
                    output_dir: PathBuf::new(),
                    server: None,
                },
                1,
                FileQuery::default(),
            )
            .is_err()
        );
    }

    struct StubSource {
        id: SourceId,
        project_name: Option<String>,
        files: Vec<ProjectFile>,
        reject_version: bool,
    }

    #[async_trait]
    impl Source for StubSource {
        fn id(&self) -> &SourceId {
            &self.id
        }
        async fn search(&self, _query: &SearchQuery) -> Result<SearchPage> {
            unreachable!()
        }
        async fn game_versions(&self) -> Result<Vec<String>> {
            unreachable!()
        }
        async fn get_project(&self, _project: &ProjectRef) -> Result<Project> {
            unreachable!()
        }
        async fn get_project_info(&self, _project: &ProjectRef) -> Result<ProjectInfo> {
            Err(anyhow!("metadata unavailable"))
        }
        async fn resolve_project(&self, id_or_slug: &str) -> Result<ProjectRef> {
            self.files
                .first()
                .map(|file| file.reference.project.clone())
                .ok_or_else(|| anyhow!("project {id_or_slug:?} not found"))
        }
        async fn resolve_project_summary(&self, id_or_slug: &str) -> Result<ResolvedProject> {
            Ok(ResolvedProject {
                reference: self.resolve_project(id_or_slug).await?,
                name: self.project_name.clone(),
            })
        }
        async fn list_files(&self, _project: &ProjectRef, query: &FileQuery) -> Result<FilePage> {
            if self.reject_version
                && let Some(version) = &query.version
            {
                return Err(anyhow!("unsupported version filter {version:?}"));
            }
            let matching: Vec<_> = self
                .files
                .iter()
                .filter(|file| {
                    query
                        .version
                        .as_deref()
                        .is_none_or(|target| file.version.as_deref() == Some(target))
                })
                .cloned()
                .collect();
            let total = matching.len() as u64;
            let page: Vec<_> = matching
                .into_iter()
                .skip(query.offset as usize)
                .take(query.limit as usize)
                .collect();
            Ok(FilePage {
                files: page,
                offset: query.offset,
                total: Some(total),
            })
        }
        async fn get_file(&self, file: &FileRef) -> Result<ProjectFile> {
            self.files
                .iter()
                .find(|candidate| candidate.reference.id == file.id)
                .cloned()
                .ok_or_else(|| anyhow!("file not found"))
        }
        async fn identify_summary(
            &self,
            _summary: &mcpm_lib::source::FileSummary,
        ) -> Result<Option<mcpm_lib::source::FileMatch>> {
            unreachable!()
        }
    }

    fn stub_file(
        source: &str,
        file_id: &str,
        version: Option<&str>,
        filename: &str,
        url: Option<&str>,
    ) -> ProjectFile {
        serde_json::from_value(serde_json::json!({
            "reference": {
                "project": { "source": source, "id": "proj" },
                "id": file_id
            },
            "name": format!("Release {file_id}"),
            "version": version,
            "release_type": "Release",
            "game_versions": ["1.21.1"],
            "loaders": ["fabric"],
            "filename": filename,
            "size": 5,
            "download_url": url,
            "hashes": [
                { "algorithm": "sha1", "value": "3e5446387982534154586a2356137c5a18477607" }
            ],
            "dependencies": []
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn ambiguous_exact_version_stops_fallback_and_returns_all_matches() {
        let dir = tempfile::tempdir().unwrap();
        let downloader = Downloader::new(
            vec![Arc::new(OfficialSource::default())],
            DownloadOptions::default(),
        )
        .unwrap();
        let s1 = PlannedSource {
            id: SourceId("modrinth".into()),
            configuration: Configuration::from("modrinth"),
            client: {
                let cell = OnceCell::new();
                let _ = cell.set(Box::new(StubSource {
                    id: SourceId("modrinth".into()),
                    project_name: Some("Sodium".into()),
                    files: vec![
                        stub_file(
                            "modrinth",
                            "verA",
                            Some("0.6.0"),
                            "sodium-a.jar",
                            Some("https://example.invalid/a.jar"),
                        ),
                        stub_file(
                            "modrinth",
                            "verB",
                            Some("0.6.0"),
                            "sodium-b.jar",
                            Some("https://example.invalid/b.jar"),
                        ),
                        stub_file(
                            "modrinth",
                            "verC",
                            Some("0.5.0"),
                            "sodium-old.jar",
                            Some("https://example.invalid/old.jar"),
                        ),
                    ],
                    reject_version: false,
                }) as Box<dyn Source>);
                cell
            },
        };
        let s2 = PlannedSource {
            id: SourceId("curseforge".into()),
            configuration: Configuration::from("curseforge"),
            client: {
                let cell = OnceCell::new();
                let _ = cell.set(Box::new(StubSource {
                    id: SourceId("curseforge".into()),
                    project_name: None,
                    files: Vec::new(),
                    reject_version: true,
                }) as Box<dyn Source>);
                cell
            },
        };
        let dest = ResolvedDestination::Directory(dir.path().to_path_buf());
        let item: DownloadSpec = "sodium@0.6.0".parse().unwrap();
        let mut stream = StreamingOutput::new(move |sender| async move {
            let mut claimed = HashSet::new();
            let outcome = download_spec_item(
                0,
                &item,
                &[&s1, &s2],
                &FileQuery::default(),
                &dest,
                false,
                &mut claimed,
                &downloader,
                &mcpm_lib::source::SourcesHttpConfig::default(),
                &sender,
            )
            .await
            .unwrap();
            match outcome {
                ItemOutcome::Ambiguous {
                    project_name,
                    version,
                    candidates,
                    ..
                } => {
                    assert_eq!(project_name.as_deref(), Some("Sodium"));
                    assert_eq!(version, "0.6.0");
                    assert_eq!(candidates.len(), 2);
                }
                ItemOutcome::Completed(_) => panic!("expected ambiguous version matches"),
            }
            Ok(())
        });
        while let Some(event) = stream.next().await {
            event.unwrap();
        }
    }

    #[tokio::test]
    async fn duplicate_filename_in_same_batch_and_multi_source_combined_errors() {
        let dir = tempfile::tempdir().unwrap();
        let downloader = Downloader::new(
            vec![Arc::new(OfficialSource::default())],
            DownloadOptions::default(),
        )
        .unwrap();

        let stub = StubSource {
            id: SourceId("modrinth".into()),
            project_name: Some("Sodium".into()),
            files: vec![stub_file(
                "modrinth",
                "ver1",
                Some("1.0.0"),
                "same.jar",
                Some("https://example.invalid/same.jar"),
            )],
            reject_version: false,
        };
        let mut claimed = HashSet::from(["same.jar".to_owned()]);
        let item: DownloadSpec = "sodium".parse().unwrap();
        let first_dir = ResolvedDestination::Directory(dir.path().to_path_buf());
        let mut stream = StreamingOutput::new(move |sender| async move {
            let result = resolve_and_transfer(
                0,
                &item,
                &stub,
                &FileQuery::default(),
                &first_dir,
                true,
                &mut claimed,
                &downloader,
                &sender,
            )
            .await;
            assert!(matches!(result, Err(TransferFailure::Local(_))));
            Ok(())
        });
        while let Some(event) = stream.next().await {
            event.unwrap();
        }

        let s1 = PlannedSource {
            id: SourceId("modrinth".into()),
            configuration: Configuration::from("modrinth"),
            client: {
                let cell = OnceCell::new();
                let _ = cell.set(Box::new(StubSource {
                    id: SourceId("modrinth".into()),
                    project_name: None,
                    files: Vec::new(),
                    reject_version: false,
                }) as Box<dyn Source>);
                cell
            },
        };
        let s2 = PlannedSource {
            id: SourceId("curseforge".into()),
            configuration: Configuration::from("curseforge"),
            client: {
                let cell = OnceCell::new();
                let _ = cell.set(Box::new(StubSource {
                    id: SourceId("curseforge".into()),
                    project_name: None,
                    files: vec![stub_file("curseforge", "ver1", None, "blocked.jar", None)],
                    reject_version: true,
                }) as Box<dyn Source>);
                cell
            },
        };
        let downloader = Downloader::new(
            vec![Arc::new(OfficialSource::default())],
            DownloadOptions::default(),
        )
        .unwrap();
        let dir_path = ResolvedDestination::Directory(dir.path().to_path_buf());
        let item: DownloadSpec = "missing-mod@1.0.0".parse().unwrap();
        let mut stream = StreamingOutput::new(move |sender| async move {
            let mut claimed = HashSet::new();
            let err = download_spec_item(
                0,
                &item,
                &[&s1, &s2],
                &FileQuery::default(),
                &dir_path,
                false,
                &mut claimed,
                &downloader,
                &mcpm_lib::source::SourcesHttpConfig::default(),
                &sender,
            )
            .await
            .unwrap_err();
            assert!(mcpm_exec::error::contains::<CombinedError>(err.as_ref()));
            Ok(())
        });
        while let Some(event) = stream.next().await {
            event.unwrap();
        }
    }
}
