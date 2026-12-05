//! Host-side Mod source download and server installation over provider-agnostic `Source` interfaces.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    str::FromStr,
};

use anyhow::{Context, Result, anyhow, ensure};
use kacco_exec::{
    error::PortableError,
    operation::{Operation, StreamSender, StreamingOutput},
};
use kacco_lib::{
    download::{self, Downloader, LocalDownloadError},
    local::{
        mcmod::{ModDirectory, dependency::graph::build},
        modloader::ModLoaderKind,
        runtime::RuntimeEnvironment,
    },
    source::{
        DependencyKind, DependencyTarget, FileDependency, FileId, FileQuery, FileRef, ProjectFile,
        Source, SourceId, validate_safe_filename,
    },
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::{OnceCell, mpsc, watch};

use super::{
    Configuration, TargetSpecError, build_source_from_downloader, combine_source_errors,
    ensure_selected_source, server,
    target::{parse_prefix, validate_project, validate_segment},
    validate_unique_sources,
};

const VERSION_PAGE_LIMIT: u32 = 100;

// region: download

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
        let dry_run = input.dry_run;
        let resolve_config = backend_config.clone();
        let (destination, query, server_context) = tokio::task::spawn_blocking(move || {
            resolve_target(
                input.target,
                item_count,
                input.query,
                dry_run,
                &resolve_config,
            )
        })
        .await??;
        let downloader = backend_config.build_downloader(&input.mirror_overrides)?;
        let items = input.items;
        let overwrite = input.overwrite;

        Ok(StreamingOutput::new(move |sender| async move {
            run_downloads(
                planned_sources,
                items,
                query,
                destination,
                server_context,
                overwrite,
                dry_run,
                &downloader,
                &sender,
            )
            .await
        }))
    }
}

// endregion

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
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub mirror_overrides: crate::config::MirrorOverrides,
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
        validate_project(self.source.as_deref(), &self.project)?;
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
        let (source, project) = parse_prefix(target_part);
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

impl From<TargetSpecError> for DownloadSpecError {
    fn from(error: TargetSpecError) -> Self {
        match error {
            TargetSpecError::Empty => Self::Empty,
            TargetSpecError::UnknownSource { name } => Self::UnknownSource { name },
            TargetSpecError::InvalidSegment { label, value } => {
                Self::InvalidSegment { label, value }
            }
        }
    }
}

/// Verified downloaded (or dry-run planned) archive metadata emitted once per completed item.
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
    #[serde(default)]
    pub dry_run: bool,
}

/// Upstream required dependency declared by an installed/resolved file that was not requested in
/// the same install batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequiredDependencyNotice {
    pub source: SourceId,
    pub project_id: String,
    pub required_by: Vec<String>,
}

/// Enabled mod archive in `mods/` declaring the same top-level `(loader, modid)` as a newly
/// installed mod file under a different filename.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateModIdNotice {
    pub loader: String,
    pub modid: String,
    pub installed_filename: String,
    pub existing_filenames: Vec<String>,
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
    TransferAttempt {
        index: usize,
        source: String,
        mirror: String,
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
    InstallNotices {
        required_dependencies: Vec<RequiredDependencyNotice>,
        duplicate_modids: Vec<DuplicateModIdNotice>,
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
    async fn client(&self, downloader: &Downloader) -> Result<&dyn Source> {
        let client = self
            .client
            .get_or_try_init(|| async {
                build_source_from_downloader(&self.configuration, downloader)
            })
            .await?;
        Ok(client.as_ref())
    }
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
    Ok(validate_unique_sources(&configurations)?
        .into_iter()
        .zip(configurations)
        .map(|(description, configuration)| PlannedSource {
            id: description.id,
            configuration,
            client: OnceCell::new(),
        })
        .collect())
}

fn validate_items(items: &[DownloadItem], sources: &[PlannedSource]) -> Result<()> {
    ensure!(
        !items.is_empty(),
        "provide at least one project ID or slug to download"
    );
    for item in items {
        if let DownloadItem::Spec(spec) = item {
            spec.validate()?;
            ensure_selected_source(
                sources.iter().map(|candidate| candidate.id.0.as_str()),
                spec.source.as_deref(),
                &spec.raw,
            )?;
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

#[derive(Debug)]
struct ServerInstallContext {
    mods_dir: PathBuf,
    loader: ModLoaderKind,
    environment: RuntimeEnvironment,
    parallelism: usize,
}

fn resolve_target(
    target: Target,
    item_count: usize,
    mut query: FileQuery,
    dry_run: bool,
    backend_config: &crate::config::BackendConfig,
) -> Result<(ResolvedDestination, FileQuery, Option<ServerInstallContext>)> {
    let mut server_context = None;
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
            ensure_output_file(&output_file, dry_run)?;
            ResolvedDestination::File(output_file)
        }
        Target::Directory { output_dir, server } => {
            if let Some(context) = server {
                context.apply(&mut query.game_versions, &mut query.loaders)?;
            }
            ensure_output_dir(&output_dir, dry_run)?;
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
            ensure_output_dir(&dir, dry_run)?;
            let mut environment = backend_config.runtime_environment()?;
            environment.cache.stash = server.runtime().cache.stash.clone();
            server_context = Some(ServerInstallContext {
                mods_dir: dir.clone(),
                loader: loader.loader,
                environment,
                parallelism: backend_config.runtime.default_parallelism().get(),
            });
            match filename {
                Some(name) => {
                    let output_file = dir.join(name);
                    ensure_output_file(&output_file, dry_run)?;
                    ResolvedDestination::File(output_file)
                }
                None => ResolvedDestination::Directory(dir),
            }
        }
    };
    query.version = None;
    query.offset = 0;
    query.limit = 1;
    Ok((destination, query, server_context))
}

fn ensure_output_file(path: &Path, dry_run: bool) -> Result<()> {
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
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        ensure_output_dir(parent, dry_run)?;
    }
    Ok(())
}

fn ensure_output_dir(path: &Path, dry_run: bool) -> Result<()> {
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
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if dry_run {
                for ancestor in path.ancestors().skip(1) {
                    if ancestor.as_os_str().is_empty() {
                        break;
                    }
                    match fs::metadata(ancestor) {
                        Ok(metadata) => {
                            ensure!(
                                metadata.is_dir(),
                                "download output ancestor is not a directory: {ancestor:?}"
                            );
                            break;
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                        Err(err) => {
                            return Err(err).with_context(|| {
                                format!("failed to inspect download directory {ancestor:?}")
                            });
                        }
                    }
                }
                Ok(())
            } else {
                fs::create_dir_all(path)
                    .with_context(|| format!("failed to create download directory {path:?}"))
            }
        }
        Err(error) => {
            Err(error).with_context(|| format!("failed to inspect download directory {path:?}"))
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_downloads(
    sources: Vec<PlannedSource>,
    items: Vec<DownloadItem>,
    query: FileQuery,
    destination: ResolvedDestination,
    server_context: Option<ServerInstallContext>,
    overwrite: bool,
    dry_run: bool,
    downloader: &Downloader,
    sender: &StreamSender<Event>,
) -> Result<()> {
    sender
        .send(Event::Prepared {
            destination: destination.path().to_path_buf(),
            total: items.len(),
        })
        .await?;

    let mut claimed_filenames = HashSet::new();
    let mut completed_items = Vec::new();
    let mut requested_projects: HashSet<(String, String)> = HashSet::new();
    for item in &items {
        match item {
            DownloadItem::Spec(spec) => {
                if let Some(source) = &spec.source {
                    requested_projects.insert((source.clone(), spec.project.clone()));
                }
            }
            DownloadItem::Resolved { file, .. } => {
                requested_projects.insert((
                    file.reference.project.source.0.clone(),
                    file.reference.project.id.0.clone(),
                ));
            }
        }
    }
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
                    dry_run,
                    &mut claimed_filenames,
                    downloader,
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
                dry_run,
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
            Ok(ItemOutcome::Completed(completed)) => {
                succeeded += 1;
                requested_projects.insert((
                    completed.record.source.0.clone(),
                    completed.record.reference.project.id.0.clone(),
                ));
                let record = completed.record.clone();
                completed_items.push(completed);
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

    if let Some(server_ctx) = server_context
        && succeeded > 0
    {
        let required_dependencies =
            collect_required_dependency_notices(&completed_items, &requested_projects);
        let duplicate_modids = if !dry_run {
            let installed_filenames: Vec<String> = completed_items
                .iter()
                .map(|item| item.record.filename.clone())
                .collect();
            tokio::task::spawn_blocking(move || {
                detect_duplicate_modids(&server_ctx, &installed_filenames)
            })
            .await
            .context("post-install duplicate mod scan worker failed")??
        } else {
            Vec::new()
        };
        if !required_dependencies.is_empty() || !duplicate_modids.is_empty() {
            sender
                .send(Event::InstallNotices {
                    required_dependencies,
                    duplicate_modids,
                })
                .await?;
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
struct CompletedItem {
    record: DownloadedRecord,
    dependencies: Vec<FileDependency>,
}

#[derive(Debug)]
enum ItemOutcome {
    Completed(CompletedItem),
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
    dry_run: bool,
    claimed_filenames: &mut HashSet<String>,
    downloader: &Downloader,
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
        let source = match planned.client(downloader).await {
            Ok(client) => client,
            Err(error) => {
                errors.push(error.context(format!(
                    "source {:?} failed for {:?}",
                    planned.id.0, item.raw
                )));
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
            dry_run,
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
                errors.push(error.context(format!(
                    "source {:?} failed for {:?}",
                    planned.id.0, item.raw
                )));
            }
        }
    }
    Err(combine_source_errors(
        format!("failed to download {:?}", item.raw),
        errors,
    ))
}

#[allow(clippy::too_many_arguments)]
async fn resolve_and_transfer(
    index: usize,
    item: &DownloadSpec,
    source: &dyn Source,
    query: &FileQuery,
    destination: &ResolvedDestination,
    overwrite: bool,
    dry_run: bool,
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
            *file,
            destination,
            overwrite,
            dry_run,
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
    dry_run: bool,
    claimed_filenames: &mut HashSet<String>,
    downloader: &Downloader,
    sender: &StreamSender<Event>,
) -> std::result::Result<CompletedItem, TransferFailure> {
    let request = file.download_request().map_err(TransferFailure::Source)?;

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

    let dependencies = file.dependencies;

    if dry_run {
        check_dry_run_destination(&target_path, overwrite).map_err(TransferFailure::Local)?;
        if let Some(claimed) = track_filename {
            claimed_filenames.insert(claimed);
        }
        return Ok(CompletedItem {
            record: DownloadedRecord {
                input: input.to_owned(),
                source: file.reference.project.source.clone(),
                reference: file.reference,
                project_name,
                name: file.name,
                version: file.version,
                filename,
                size: file.size,
                path: target_path,
                dry_run: true,
            },
            dependencies,
        });
    }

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
        &file.reference.project.source.0,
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
    Ok(CompletedItem {
        record: DownloadedRecord {
            input: input.to_owned(),
            source: file.reference.project.source.clone(),
            reference: file.reference,
            project_name,
            name: file.name,
            version: file.version,
            filename,
            size: outcome.size,
            path: outcome.destination,
            dry_run: false,
        },
        dependencies,
    })
}

fn check_dry_run_destination(target_path: &Path, overwrite: bool) -> Result<()> {
    match fs::symlink_metadata(target_path) {
        Ok(metadata) => {
            ensure!(
                !metadata.is_dir(),
                "download output path is a directory: {target_path:?}"
            );
            if !overwrite {
                return Err(anyhow!(
                    "destination file already exists: {target_path:?}"
                ));
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => {
            Err(error).with_context(|| format!("failed to inspect destination path {target_path:?}"))
        }
    }
}

fn collect_required_dependency_notices(
    completed: &[CompletedItem],
    requested_projects: &HashSet<(String, String)>,
) -> Vec<RequiredDependencyNotice> {
    let mut grouped: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for item in completed {
        let requester = item
            .record
            .project_name
            .clone()
            .unwrap_or_else(|| item.record.filename.clone());
        for dependency in &item.dependencies {
            if dependency.kind != DependencyKind::Required {
                continue;
            }
            let (source_id, project_id) = match &dependency.target {
                DependencyTarget::Project(project) => {
                    (project.source.0.clone(), project.id.0.clone())
                }
                DependencyTarget::File(file_ref) => (
                    file_ref.project.source.0.clone(),
                    file_ref.project.id.0.clone(),
                ),
                DependencyTarget::Filename(_) => continue,
            };
            if requested_projects.contains(&(source_id.clone(), project_id.clone())) {
                continue;
            }
            grouped
                .entry((source_id, project_id))
                .or_default()
                .insert(requester.clone());
        }
    }
    grouped
        .into_iter()
        .map(|((source, project_id), required_by)| RequiredDependencyNotice {
            source: SourceId(source),
            project_id,
            required_by: required_by.into_iter().collect(),
        })
        .collect()
}

fn detect_duplicate_modids(
    context: &ServerInstallContext,
    installed_filenames: &[String],
) -> Result<Vec<DuplicateModIdNotice>> {
    let mod_dir = ModDirectory::new(context.mods_dir.clone())
        .with_context(|| format!("failed to open mod directory {:?}", context.mods_dir))?;
    let enabled_entries: Vec<_> = mod_dir
        .entries()?
        .into_iter()
        .filter(|entry| entry.is_enabled())
        .collect();
    if enabled_entries.is_empty() {
        return Ok(Vec::new());
    }
    let options =
        build::BuildOptions::new(&context.environment).with_parallelism(context.parallelism);
    let inspected = build::inspect_entries(
        &enabled_entries,
        &[context.loader],
        &options,
        |error| {
            tracing::debug!(
                error = %format!("{error:#}"),
                "Skipping mod identification error during post-install duplicate scan"
            );
        },
        |_, _| Ok(()),
        || Ok(()),
    )?;

    let mut providers_by_id: HashMap<(String, String), BTreeSet<String>> = HashMap::new();
    let mut ids_by_file: HashMap<String, BTreeSet<(String, String)>> = HashMap::new();
    for item in &inspected {
        let filename = item.entry.filename().to_owned();
        for metadata in &item.metadata {
            let loader = metadata.loader.as_str().to_owned();
            for info in &metadata.mods {
                let key = (loader.clone(), info.modid.clone());
                providers_by_id
                    .entry(key.clone())
                    .or_default()
                    .insert(filename.clone());
                ids_by_file.entry(filename.clone()).or_default().insert(key);
            }
        }
    }

    let mut installed_set: BTreeSet<&str> = BTreeSet::new();
    for filename in installed_filenames {
        installed_set.insert(filename.as_str());
    }

    let mut notices = Vec::new();
    for installed_filename in installed_set {
        let Some(ids) = ids_by_file.get(installed_filename) else {
            continue;
        };
        for (loader, modid) in ids {
            let Some(providers) = providers_by_id.get(&(loader.clone(), modid.clone())) else {
                continue;
            };
            let existing_filenames: Vec<String> = providers
                .iter()
                .filter(|other| other.as_str() != installed_filename)
                .cloned()
                .collect();
            if !existing_filenames.is_empty() {
                notices.push(DuplicateModIdNotice {
                    loader: loader.clone(),
                    modid: modid.clone(),
                    installed_filename: installed_filename.to_owned(),
                    existing_filenames,
                });
            }
        }
    }
    notices.sort_by(|left, right| {
        left.loader
            .cmp(&right.loader)
            .then_with(|| left.modid.cmp(&right.modid))
            .then_with(|| left.installed_filename.cmp(&right.installed_filename))
    });
    Ok(notices)
}

enum FileLookup {
    Single(Box<ProjectFile>),
    Ambiguous {
        version: String,
        candidates: Vec<ProjectFile>,
    },
}

async fn lookup_files(
    source: &dyn Source,
    project: &kacco_lib::source::ProjectRef,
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
            Ok(FileLookup::Single(Box::new(file)))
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
                1 => Ok(FileLookup::Single(Box::new(matches.remove(0)))),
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
            Ok(FileLookup::Single(Box::new(file)))
        }
    }
}

enum DiscreteTransferNotice {
    AttemptStarted { mirror: String },
    Verifying,
}

#[allow(clippy::too_many_arguments)]
async fn transfer_with_progress(
    index: usize,
    source_id: &str,
    filename: &str,
    downloader: &Downloader,
    request: &download::DownloadRequest,
    destination: &Path,
    overwrite: bool,
    sender: &StreamSender<Event>,
) -> std::result::Result<download::DownloadOutcome, TransferFailure> {
    let (discrete_tx, mut discrete_rx) = mpsc::unbounded_channel::<DiscreteTransferNotice>();
    let (bytes_tx, mut bytes_rx) = watch::channel::<Option<(u64, Option<u64>)>>(None);
    let checkpoint = sender.clone();
    let observe = move |event: download::Event<'_>| {
        checkpoint.checkpoint()?;
        match event {
            download::Event::AttemptStarted { source, .. } => {
                bytes_tx.send_replace(None);
                let _ = discrete_tx.send(DiscreteTransferNotice::AttemptStarted {
                    mirror: source.to_owned(),
                });
            }
            download::Event::Bytes { received, total } => {
                bytes_tx.send_replace(Some((received, total)));
            }
            download::Event::Verifying => {
                bytes_tx.send_replace(None);
                let _ = discrete_tx.send(DiscreteTransferNotice::Verifying);
            }
            download::Event::AttemptFailed { .. } => {
                bytes_tx.send_replace(None);
            }
            download::Event::Completed { .. } => {}
        }
        Ok(())
    };

    let future = downloader.download_to_with_options(request, destination, overwrite, &observe);
    tokio::pin!(future);
    let result = loop {
        tokio::select! {
            biased;
            outcome = &mut future => break outcome,
            Some(notice) = discrete_rx.recv() => {
                let event = match notice {
                    DiscreteTransferNotice::AttemptStarted { mirror } => Event::TransferAttempt {
                        index,
                        source: source_id.to_owned(),
                        mirror,
                        filename: filename.to_owned(),
                        total: request.size(),
                    },
                    DiscreteTransferNotice::Verifying => Event::Verifying {
                        index,
                        filename: filename.to_owned(),
                    },
                };
                sender
                    .send(event)
                    .await
                    .map_err(|error| TransferFailure::Local(error.into()))?;
            }
            changed = bytes_rx.changed() => {
                if changed.is_err() {
                    continue;
                }
                let latest = *bytes_rx.borrow_and_update();
                if let Some((received, total)) = latest {
                    sender
                        .send(Event::TransferProgress {
                            index,
                            received,
                            total,
                        })
                        .await
                        .map_err(|error| TransferFailure::Local(error.into()))?;
                }
            }
        }
    };

    match result {
        Ok(outcome) => Ok(outcome),
        Err(error) => {
            if kacco_exec::error::contains::<LocalDownloadError>(error.as_ref()) {
                Err(TransferFailure::Local(error))
            } else {
                Err(TransferFailure::Source(error))
            }
        }
    }
}

#[derive(Debug)]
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
    use std::sync::Arc;

    use super::*;
    use async_trait::async_trait;
    use kacco_lib::{
        download::{DownloadOptions, sources::OfficialSource},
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
        assert_eq!(
            file_pinned.selector,
            FileSelector::FileId("yaoBL9D9".into())
        );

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
        kacco_lib::local::mc::server::MinecraftServer::create(
            vanilla.path(),
            MinecraftServerMetadata {
                version: SERVER_METADATA_VERSION,
                minecraft_version: "1.21.1".into(),
                loader: ServerLoader::Vanilla,
            },
        )
        .unwrap();
        let cfg = crate::config::BackendConfig::default();
        let err = resolve_target(
            Target::ServerMods {
                server: vanilla.path().to_path_buf(),
                default_version: true,
                filename: None,
            },
            1,
            FileQuery::default(),
            false,
            &cfg,
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("Vanilla"));

        let fabric = tempfile::tempdir().unwrap();
        kacco_lib::local::mc::server::MinecraftServer::create(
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
        let (dest, query, ctx) = resolve_target(
            Target::ServerMods {
                server: fabric.path().to_path_buf(),
                default_version: true,
                filename: None,
            },
            2,
            FileQuery::default(),
            false,
            &cfg,
        )
        .unwrap();
        assert!(ctx.is_some());
        assert_eq!(
            dest,
            ResolvedDestination::Directory(fabric.path().join("mods"))
        );
        assert!(fabric.path().join("mods").is_dir());
        assert_eq!(query.loaders, vec!["fabric"]);
        assert_eq!(query.game_versions, vec!["1.21.1"]);

        // --all-versions relaxes game_versions while keeping the server's declared loader.
        let (dest, query, _) = resolve_target(
            Target::ServerMods {
                server: fabric.path().to_path_buf(),
                default_version: false,
                filename: Some("custom-sodium.jar".into()),
            },
            1,
            FileQuery::default(),
            false,
            &cfg,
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
                false,
                &cfg,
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
                false,
                &cfg,
            )
            .is_err()
        );

        let out_root = tempfile::tempdir().unwrap();
        let nested_file = out_root.path().join("nested/mod.jar");
        let (dest, _, _) = resolve_target(
            Target::File {
                output_file: nested_file.clone(),
                server: None,
            },
            1,
            FileQuery::default(),
            false,
            &cfg,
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
                false,
                &cfg,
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
                false,
                &cfg,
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
                false,
                &cfg,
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
                false,
                &cfg,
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
            _summary: &kacco_lib::source::FileSummary,
        ) -> Result<Option<kacco_lib::source::FileMatch>> {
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
            "kacco-test/1.0",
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
                false,
                &mut claimed,
                &downloader,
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
            "kacco-test/1.0",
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
                false,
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
            "kacco-test/1.0",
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
                false,
                &mut claimed,
                &downloader,
                &sender,
            )
            .await
            .unwrap_err();
            assert!(kacco_exec::error::contains::<kacco_exec::error::CombinedError>(err.as_ref()));
            Ok(())
        });
        while let Some(event) = stream.next().await {
            event.unwrap();
        }
    }

    #[tokio::test]
    async fn dry_run_does_not_create_directories_and_still_checks_collisions() {
        let cfg = crate::config::BackendConfig::default();
        let root = tempfile::tempdir().unwrap();
        let nonexistent_dir = root.path().join("does-not-exist/nested");
        let (dest, _, _) = resolve_target(
            Target::Directory {
                output_dir: nonexistent_dir.clone(),
                server: None,
            },
            1,
            FileQuery::default(),
            true,
            &cfg,
        )
        .unwrap();
        assert_eq!(dest, ResolvedDestination::Directory(nonexistent_dir.clone()));
        assert!(
            !nonexistent_dir.exists(),
            "dry_run must not create missing directories"
        );

        // Collision on existing file fails under dry_run when overwrite == false, succeeds when true.
        let existing_dir = tempfile::tempdir().unwrap();
        fs::write(existing_dir.path().join("sodium.jar"), b"existing").unwrap();
        let downloader = Downloader::new(
            vec![Arc::new(OfficialSource::default())],
            DownloadOptions::default(),
            "kacco-test/1.0",
        )
        .unwrap();
        let file = stub_file(
            "modrinth",
            "ver1",
            Some("0.6.0"),
            "sodium.jar",
            Some("https://example.invalid/sodium.jar"),
        );
        let dir_dest = ResolvedDestination::Directory(existing_dir.path().to_path_buf());
        let file_for_fail = file.clone();
        let dest_for_fail = dir_dest.clone();
        let dl_fail = Downloader::new(
            vec![Arc::new(OfficialSource::default())],
            DownloadOptions::default(),
            "kacco-test/1.0",
        )
        .unwrap();
        let mut fail_stream = StreamingOutput::new(move |sender| async move {
            let mut claimed = HashSet::new();
            let err = transfer_resolved_file(
                0,
                "sodium",
                Some("Sodium".into()),
                file_for_fail,
                &dest_for_fail,
                false,
                true,
                &mut claimed,
                &dl_fail,
                &sender,
            )
            .await;
            assert!(matches!(err, Err(TransferFailure::Local(_))));
            Ok(())
        });
        while let Some(event) = fail_stream.next().await {
            event.unwrap();
        }

        let mut ok_stream = StreamingOutput::new(move |sender| async move {
            let mut claimed = HashSet::new();
            let completed = transfer_resolved_file(
                0,
                "sodium",
                Some("Sodium".into()),
                file,
                &dir_dest,
                true,
                true,
                &mut claimed,
                &downloader,
                &sender,
            )
            .await
            .unwrap();
            assert!(completed.record.dry_run);
            assert_eq!(completed.record.filename, "sodium.jar");
            Ok(())
        });
        while let Some(event) = ok_stream.next().await {
            event.unwrap();
        }
        assert_eq!(
            fs::read(existing_dir.path().join("sodium.jar")).unwrap(),
            b"existing"
        );
    }

    #[test]
    fn install_notices_extract_unrequested_required_deps_and_detect_duplicate_top_level_modids() {
        use std::io::Write;
        use zip::{ZipWriter, write::SimpleFileOptions};

        let mut file = stub_file(
            "modrinth",
            "ver1",
            Some("1.0.0"),
            "iris.jar",
            Some("https://example.invalid/iris.jar"),
        );
        file.dependencies = vec![
            FileDependency {
                target: DependencyTarget::Project(ProjectRef {
                    source: SourceId("modrinth".into()),
                    id: kacco_lib::source::ProjectId("AANobbMI".into()),
                }),
                kind: DependencyKind::Required,
            },
            FileDependency {
                target: DependencyTarget::Project(ProjectRef {
                    source: SourceId("modrinth".into()),
                    id: kacco_lib::source::ProjectId("P7dR8mSH".into()),
                }),
                kind: DependencyKind::Required,
            },
            FileDependency {
                target: DependencyTarget::Project(ProjectRef {
                    source: SourceId("modrinth".into()),
                    id: kacco_lib::source::ProjectId("opt-id".into()),
                }),
                kind: DependencyKind::Optional,
            },
        ];
        let completed = vec![CompletedItem {
            record: DownloadedRecord {
                input: "iris".into(),
                source: SourceId("modrinth".into()),
                reference: file.reference.clone(),
                project_name: Some("Iris".into()),
                name: file.name.clone(),
                version: file.version.clone(),
                filename: file.filename.clone(),
                size: file.size,
                path: PathBuf::from("mods/iris.jar"),
                dry_run: false,
            },
            dependencies: file.dependencies,
        }];
        let requested = HashSet::from([("modrinth".to_owned(), "AANobbMI".to_owned())]);
        let reqs = collect_required_dependency_notices(&completed, &requested);
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].source.0, "modrinth");
        assert_eq!(reqs[0].project_id, "P7dR8mSH");
        assert_eq!(reqs[0].required_by, vec!["Iris".to_owned()]);

        // Post-install duplicate top-level (loader, modid) check ignores .jar.disabled.
        let mods_dir = tempfile::tempdir().unwrap();
        for (name, modid) in [
            ("sodium-0.5.jar", "sodium"),
            ("sodium-0.6.jar", "sodium"),
            ("sodium-0.4.jar.disabled", "sodium"),
        ] {
            let f = fs::File::create(mods_dir.path().join(name)).unwrap();
            let mut zip = ZipWriter::new(f);
            zip.start_file("fabric.mod.json", SimpleFileOptions::default())
                .unwrap();
            let meta = serde_json::json!({
                "schemaVersion": 1,
                "id": modid,
                "version": "1.0.0",
                "name": "Sodium"
            });
            zip.write_all(meta.to_string().as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        let ctx = ServerInstallContext {
            mods_dir: mods_dir.path().to_path_buf(),
            loader: ModLoaderKind::Fabric,
            environment: RuntimeEnvironment::new().with_mods_cache(None),
            parallelism: 2,
        };
        let dups = detect_duplicate_modids(&ctx, &["sodium-0.6.jar".to_owned()]).unwrap();
        assert_eq!(dups.len(), 1);
        assert_eq!(dups[0].loader, "fabric");
        assert_eq!(dups[0].modid, "sodium");
        assert_eq!(dups[0].installed_filename, "sodium-0.6.jar");
        assert_eq!(dups[0].existing_filenames, vec!["sodium-0.5.jar".to_owned()]);
    }
}
