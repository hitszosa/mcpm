//! Shared remote Mod download arguments, streaming execution, disambiguation, and presentation.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result, anyhow, ensure};
use clap::{Args, builder::StyledStr};
use kacco::{
    config::MirrorOverrides,
    operations::mods::source::{
        Configuration,
        download::{
            Download, DownloadItem, DownloadSpec, DuplicateModIdNotice, Event, FileSelector, Input,
            RequiredDependencyNotice, Target,
        },
        server::Context as ServerContext,
    },
};
use kacco_exec::service::Executor;
use kacco_lib::source::{FileQuery, SourceId};
use kacco_rich::rich;

use super::{Channel, SourcesArgs};
use crate::{
    cli::mirror::MirrorArgs,
    commands::{CommandOutcome, execution::Runtime, stdin},
    display::style::text,
    help::Help,
    output::{
        self as output_mode, OUTPUT_OPTIONS_HEADING, OutputFormat, ToConsole,
        json as json_output,
        shared::source::download::{
            self as download_contract, InstallNoticesView, ItemEntry, ItemOutcome, RecordView,
            SummaryView,
        },
    },
    progress::Progress,
    ssh::SshArgs,
};

mod selector;

/// Arguments shared by `mods source download` and `mods install`.
#[derive(Args, Debug)]
pub(in crate::commands) struct CommonArgs {
    /// Targets as [source:]project[@version | @file:file_id]; redirected stdin appends one per line.
    #[arg(
        value_name = "[SOURCE:]PROJECT[@VERSION|@file:FILE_ID]",
        num_args = 0..
    )]
    projects: Vec<DownloadSpec>,
    #[command(flatten, next_help_heading = "Query options")]
    sources: SourcesArgs,
    #[command(flatten)]
    mirror: MirrorArgs,
    /// Exact author-declared mod version to match (single target only; conflicts with --file-id).
    #[arg(
        long,
        value_name = "VERSION",
        conflicts_with = "file_id",
        help_heading = "Query options"
    )]
    mod_version: Option<String>,
    /// Exact platform file ID to download (single target only; conflicts with --mod-version).
    #[arg(
        long,
        value_name = "FILE_ID",
        conflicts_with = "mod_version",
        help_heading = "Query options"
    )]
    file_id: Option<String>,
    /// Filter files by release channel when no explicit file ID is specified.
    #[arg(long, value_enum, help_heading = "Query options")]
    release_type: Option<Channel>,
    /// Replace existing destination files after verifying the downloaded bytes.
    #[arg(short = 'f', long, help_heading = OUTPUT_OPTIONS_HEADING)]
    force: bool,
    /// Resolve targets and validate destination collisions without creating directories or writing files.
    #[arg(short = 'n', long, help_heading = OUTPUT_OPTIONS_HEADING)]
    dry_run: bool,
}

struct PreparedCommon {
    items: Vec<DownloadSpec>,
    sources: Vec<Configuration>,
    mirror_overrides: MirrorOverrides,
    release_type: Option<Channel>,
    force: bool,
    dry_run: bool,
}

impl CommonArgs {
    /// Validates local CLI arguments and redirected stdin before opening any SSH executor.
    fn prepare(mut self) -> Result<PreparedCommon> {
        for line in stdin::lines()? {
            let trimmed = line.trim();
            let spec: DownloadSpec = trimmed
                .parse()
                .with_context(|| format!("invalid target from stdin {trimmed:?}"))?;
            self.projects.push(spec);
        }
        ensure!(
            !self.projects.is_empty(),
            "provide project IDs or slugs as arguments or one per stdin line"
        );
        match (self.mod_version, self.file_id) {
            (Some(version), None) => {
                ensure!(
                    self.projects.len() == 1,
                    "--mod-version requires exactly one target"
                );
                let item = &mut self.projects[0];
                ensure!(
                    item.selector == FileSelector::Latest,
                    "cannot combine --mod-version with an inline @ selector in {:?}",
                    item.raw
                );
                item.selector = FileSelector::Version(version);
                item.validate()?;
            }
            (None, Some(file_id)) => {
                ensure!(
                    self.projects.len() == 1,
                    "--file-id requires exactly one target"
                );
                let item = &mut self.projects[0];
                ensure!(
                    item.selector == FileSelector::Latest,
                    "cannot combine --file-id with an inline @ selector in {:?}",
                    item.raw
                );
                item.selector = FileSelector::FileId(file_id);
                item.validate()?;
            }
            (None, None) => {}
            (Some(_), Some(_)) => unreachable!("clap conflicts --mod-version with --file-id"),
        }
        let sources = self.sources.selected_described()?;
        for item in &self.projects {
            SourcesArgs::ensure_selected_source(&sources, item.source.as_deref(), &item.raw)?;
        }
        let sources = sources
            .into_iter()
            .map(|(configuration, _)| configuration)
            .collect();
        let mirror_overrides = self.mirror.mirror_overrides()?;
        Ok(PreparedCommon {
            items: self.projects,
            sources,
            mirror_overrides,
            release_type: self.release_type,
            force: self.force,
            dry_run: self.dry_run,
        })
    }
}

fn download_after_help() -> StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Targets",
        &rich!(
            "
            - Each target accepts `[<source>:]<project>[@<version> | @file:<file_id>]`, where `<project>` is a platform project ID or exact slug; redirected stdin appends one target per line.
            - By default, selects the newest compatible file; pass `@<version>` (or `--mod-version`) for exact version matching, or `@file:<file_id>` (or `--file-id`) to pin a specific publication.
            "
        ),
    )
    .section(
        "Behavior",
        &rich!(
            "
            - Use `-o`/`--output` for a single explicit file path, or `-O`/`--output-dir` for a directory (defaults to `.`).
            - Without `--source`/`--sources`, configured default sources are tried in order; downloaded bytes are verified against upstream size and SHA-1/SHA-512 checksums before saving.
            - Pass `-n`/`--dry-run` to resolve targets and check filename collisions without creating directories or downloading bytes; supports remote execution via `--ssh`.
            "
        ),
    )
    .section(
        "Examples",
        &rich!(
            "
            - `{tools} mods source download sodium -g 1.21.1 -l fabric -O ./downloads`
            - `{tools} mods source download sodium@mc1.21.1-0.6.0-fabric -g 1.21.1 -l fabric -o ./sodium.jar`
            - `{tools} mods source download curseforge:238222@file:5846710 -O ./downloads -n`
            - `printf '%s\\n' sodium lithium | {tools} mods source download -g 1.21.1 -l fabric -O ./downloads`
            - `{tools} mods source download sodium -g 1.21.1 -l fabric -O ./downloads --json`
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on TTY and non-TTY): download progress, file details, interactive disambiguation when an exact version matches multiple files on TTY, and a summary.
            - [JSON](primary) (`--json`): JSON object containing `destination`, `dry_run`, `summary`, `items` (`completed` / `failed` / `ambiguous` with embedded errors and candidates), and `notices`.
            "
        ),
    );
    help.finish()
}

/// File or directory download options shared by standalone and server `mods source download`.
#[derive(Args, Debug)]
#[command(after_help = download_after_help())]
pub(in crate::commands) struct DownloadArgs {
    #[command(flatten)]
    common: CommonArgs,
    /// Destination file path on the execution host (requires exactly one target).
    #[arg(
        short = 'o',
        long,
        value_name = "FILE",
        conflicts_with = "output_dir",
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    output: Option<PathBuf>,
    /// Destination directory on the execution host; defaults to . when neither -o nor -O is set.
    #[arg(
        short = 'O',
        long,
        value_name = "DIR",
        conflicts_with = "output",
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    output_dir: Option<PathBuf>,
    /// Filter files by Minecraft version when no explicit file ID is specified.
    #[arg(short = 'g', long, help_heading = "Query options")]
    game_version: Option<String>,
    /// Match any loader, e.g. forge,fabric; repeat or separate with commas.
    #[arg(
        short = 'l',
        long,
        visible_alias = "loaders",
        value_delimiter = ',',
        help_heading = "Query options"
    )]
    loader: Vec<String>,
}

enum OutputChoice {
    File(PathBuf),
    Directory(PathBuf),
}

impl OutputChoice {
    fn into_target(self, server: Option<ServerContext>) -> Target {
        match self {
            Self::File(output_file) => Target::File {
                output_file,
                server,
            },
            Self::Directory(output_dir) => Target::Directory { output_dir, server },
        }
    }
}

impl DownloadArgs {
    fn prepare(self) -> Result<(PreparedCommon, OutputChoice, FileQuery)> {
        let common = self.common.prepare()?;
        let output = match (self.output, self.output_dir) {
            (Some(file), None) => {
                ensure!(
                    common.items.len() == 1,
                    "-o/--output requires exactly one target"
                );
                OutputChoice::File(file)
            }
            (None, Some(dir)) => OutputChoice::Directory(dir),
            (None, None) => OutputChoice::Directory(PathBuf::from(".")),
            (Some(_), Some(_)) => unreachable!("clap conflicts -o with -O"),
        };
        let query = FileQuery {
            version: None,
            game_versions: self.game_version.into_iter().collect(),
            loaders: self
                .loader
                .into_iter()
                .map(|loader| loader.to_ascii_lowercase())
                .collect(),
            release_type: common.release_type.map(Into::into),
            offset: 0,
            limit: 1,
        };
        Ok((common, output, query))
    }
}

/// Standalone `mcpm-tools mods source download`.
pub(in crate::commands) fn run(args: DownloadArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = output_mode::resolve("mods source download", download_contract::MODE)?;
    let (common, output, query) = args.prepare()?;
    let runtime = Runtime::new()?;
    runtime.block_on(async move {
        let (executor, _, _) = ssh.create_executor(None).await?;
        run_at(
            format,
            common,
            query,
            output.into_target(None),
            &executor,
            "Downloaded",
            "download",
        )
        .await
    })
}

/// Server-scoped `mcpm mods source download`.
pub(in crate::commands) fn run_server_download(
    args: DownloadArgs,
    server: PathBuf,
    make_context: impl FnOnce(PathBuf) -> ServerContext,
    ssh: SshArgs,
) -> Result<CommandOutcome> {
    let format = output_mode::resolve("mods source download", download_contract::MODE)?;
    let (common, output, query) = args.prepare()?;
    let runtime = Runtime::new()?;
    runtime.block_on(async move {
        let resolved = ssh.connect_workspace(server).await?;
        run_at(
            format,
            common,
            query,
            output.into_target(Some(make_context(resolved.path))),
            &resolved.executor,
            "Downloaded",
            "download",
        )
        .await
    })
}

struct PassSummary {
    destination: Option<PathBuf>,
    succeeded: usize,
    failed: usize,
    ambiguous: Vec<selector::AmbiguousMatch>,
    downloaded_filenames: HashSet<String>,
    completed_projects: HashSet<(String, String)>,
    required_dependencies: Vec<RequiredDependencyNotice>,
    duplicate_modids: Vec<DuplicateModIdNotice>,
    json_items: BTreeMap<usize, ItemEntry>,
}

fn fallback_destination(target: &Target) -> PathBuf {
    match target {
        Target::File { output_file, .. } => output_file.clone(),
        Target::Directory { output_dir, .. } => output_dir.clone(),
        Target::ServerMods {
            server, filename, ..
        } => {
            let mods = server.join("mods");
            match filename {
                Some(name) => mods.join(name),
                None => mods,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_at(
    format: OutputFormat,
    common: PreparedCommon,
    query: FileQuery,
    target: Target,
    executor: &Executor,
    verb_past: &str,
    verb_noun: &str,
) -> Result<CommandOutcome> {
    let fallback_dest = fallback_destination(&target);
    let mut printed = false;
    let first = run_pass(
        format,
        common.dry_run,
        executor,
        Input {
            sources: common.sources,
            items: common.items.into_iter().map(DownloadItem::Spec).collect(),
            query: query.clone(),
            target: target.clone(),
            overwrite: common.force,
            dry_run: common.dry_run,
            mirror_overrides: common.mirror_overrides.clone(),
        },
        &mut printed,
    )
    .await?;

    let destination = first.destination.unwrap_or(fallback_dest);
    let mut succeeded = first.succeeded;
    let mut failed = first.failed;
    let mut ambiguous_count = 0usize;
    let mut downloaded_filenames = first.downloaded_filenames;
    let mut completed_projects = first.completed_projects;
    let mut required_dependencies = first.required_dependencies;
    let mut duplicate_modids = first.duplicate_modids;
    let mut json_items = first.json_items;

    if !first.ambiguous.is_empty() {
        if !output_mode::prompts_enabled() {
            for item in first.ambiguous {
                if format == OutputFormat::Json {
                    let err = selector::ambiguous_error(&item);
                    crate::logging::record_error(&err);
                    let error_json = selector::ambiguous_error_json(&item);
                    json_items.insert(
                        item.index,
                        ItemEntry {
                            index: item.index + 1,
                            input: item.input,
                            outcome: ItemOutcome::Ambiguous {
                                source: item.source,
                                project_name: item.project_name,
                                version: item.version,
                                candidates: item.candidates,
                                error: error_json,
                            },
                        },
                    );
                    ambiguous_count += 1;
                } else {
                    let err = selector::ambiguous_error(&item);
                    crate::diagnostics::error(&err);
                    failed += 1;
                }
            }
        } else {
            let directory_mode = matches!(
                &target,
                Target::Directory { .. } | Target::ServerMods { filename: None, .. }
            );
            let mut chosen_items = Vec::new();
            for item in first.ambiguous {
                match selector::select(&item)? {
                    Some(index) => {
                        let chosen = item.candidates.into_iter().nth(index).unwrap();
                        if directory_mode && downloaded_filenames.contains(&chosen.filename) {
                            crate::diagnostics::error(&anyhow!(
                                "duplicate destination filename {:?} within the same download batch for {:?}",
                                chosen.filename,
                                item.input
                            ));
                            failed += 1;
                            continue;
                        }
                        if directory_mode {
                            downloaded_filenames.insert(chosen.filename.clone());
                        }
                        chosen_items.push(DownloadItem::Resolved {
                            input: item.input,
                            project_name: item.project_name,
                            file: Box::new(chosen),
                        });
                    }
                    None => {
                        crate::diagnostics::error(&anyhow!(
                            "selection cancelled for {:?}",
                            item.input
                        ));
                        failed += 1;
                    }
                }
            }
            if !chosen_items.is_empty() {
                let second = run_pass(
                    format,
                    common.dry_run,
                    executor,
                    Input {
                        sources: Vec::new(),
                        items: chosen_items,
                        query,
                        target,
                        overwrite: common.force,
                        dry_run: common.dry_run,
                        mirror_overrides: common.mirror_overrides,
                    },
                    &mut printed,
                )
                .await?;
                succeeded += second.succeeded;
                failed += second.failed;
                completed_projects.extend(second.completed_projects);
                required_dependencies.extend(second.required_dependencies);
                duplicate_modids.extend(second.duplicate_modids);
            }
        }
    }

    let merged_required = merge_required_notices(required_dependencies, &completed_projects);
    let merged_duplicates = merge_duplicate_notices(duplicate_modids);

    if format == OutputFormat::Json {
        let items: Vec<ItemEntry> = json_items.into_values().collect();
        let destination_str = destination.to_string_lossy();
        let report = download_contract::Output {
            destination: &destination_str,
            dry_run: common.dry_run,
            verb_past,
            verb_noun,
            items: &items,
            notices: None,
        };
        let mut stdout = io::stdout().lock();
        json_output::write_value(&mut stdout, &report)?;
        stdout.flush()?;
        return Ok(if failed > 0 || ambiguous_count > 0 {
            CommandOutcome::Exited(1)
        } else {
            CommandOutcome::Completed
        });
    }

    let mut stdout = io::stdout().lock();
    SummaryView {
        verb_past,
        verb_noun,
        dry_run: common.dry_run,
        succeeded,
        failed,
        leading_blank: printed,
    }
    .to_console(&mut stdout, output_mode::console_mode())?;
    stdout.flush()?;

    let mut stderr = io::stderr().lock();
    InstallNoticesView {
        required_dependencies: &merged_required,
        duplicate_modids: &merged_duplicates,
    }
    .to_console(&mut stderr, output_mode::stderr_console_mode())?;
    stderr
        .flush()
        .context("failed to flush post-install notices")?;

    if failed > 0 {
        anyhow::bail!("{failed} mod {verb_noun}(s) failed");
    }
    Ok(CommandOutcome::Completed)
}

fn merge_required_notices(
    notices: Vec<RequiredDependencyNotice>,
    completed_projects: &HashSet<(String, String)>,
) -> Vec<RequiredDependencyNotice> {
    let mut grouped: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for notice in notices {
        if completed_projects.contains(&(notice.source.0.clone(), notice.project_id.clone())) {
            continue;
        }
        grouped
            .entry((notice.source.0, notice.project_id))
            .or_default()
            .extend(notice.required_by);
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

fn merge_duplicate_notices(notices: Vec<DuplicateModIdNotice>) -> Vec<DuplicateModIdNotice> {
    let mut grouped: BTreeMap<(String, String, String), BTreeSet<String>> = BTreeMap::new();
    for notice in notices {
        grouped
            .entry((notice.loader, notice.modid, notice.installed_filename))
            .or_default()
            .extend(notice.existing_filenames);
    }
    grouped
        .into_iter()
        .map(
            |((loader, modid, installed_filename), existing_filenames)| DuplicateModIdNotice {
                loader,
                modid,
                installed_filename,
                existing_filenames: existing_filenames.into_iter().collect(),
            },
        )
        .collect()
}

async fn run_pass(
    format: OutputFormat,
    dry_run: bool,
    executor: &Executor,
    input: Input,
    printed: &mut bool,
) -> Result<PassSummary> {
    let total = input.items.len();
    let mut stream = executor.call::<Download>(input).await?;
    let progress = Progress::new("Preparing mod download...", "Downloading mods");
    let mut destination = None;
    let mut item_total = total;
    let mut ambiguous = Vec::new();
    let mut downloaded_filenames = HashSet::new();
    let mut completed_projects = HashSet::new();
    let mut required_dependencies = Vec::new();
    let mut duplicate_modids = Vec::new();
    let mut json_items = BTreeMap::new();
    let mut completion = None;

    while let Some(event) = stream.next().await {
        match event? {
            Event::Prepared {
                destination: dest,
                total,
            } => {
                destination = Some(dest);
                item_total = total;
            }
            Event::Resolving {
                index,
                input,
                source,
            } => {
                progress.phase(&format!(
                    "[{}/{}] Resolving {} on {}...",
                    index + 1,
                    item_total,
                    text(&input),
                    source
                ));
            }
            Event::TransferStarted {
                index,
                source,
                filename,
                total,
            } => {
                progress.start_bytes(&format!(
                    "[{}/{}] {} ({})",
                    index + 1,
                    item_total,
                    text(&filename),
                    source
                ));
                progress.bytes(0, total);
            }
            Event::TransferAttempt {
                index,
                source,
                mirror,
                filename,
                total,
            } => {
                progress.start_bytes(&format!(
                    "[{}/{}] {} ({}, {})",
                    index + 1,
                    item_total,
                    text(&filename),
                    source,
                    mirror
                ));
                progress.bytes(0, total);
            }
            Event::TransferProgress {
                received, total, ..
            } => {
                progress.bytes(received, total);
            }
            Event::Verifying { index, filename } => {
                progress.phase(&format!(
                    "[{}/{}] Verifying {}...",
                    index + 1,
                    item_total,
                    text(&filename)
                ));
            }
            Event::ItemCompleted { index, record } => {
                downloaded_filenames.insert(record.filename.clone());
                completed_projects.insert((
                    record.source.0.clone(),
                    record.reference.project.id.0.clone(),
                ));
                if format == OutputFormat::Json {
                    let input_str = record.input.clone();
                    json_items.insert(
                        index,
                        ItemEntry {
                            index: index + 1,
                            input: input_str,
                            outcome: ItemOutcome::Completed(record),
                        },
                    );
                } else {
                    let leading_blank = *printed;
                    progress.suspend(|| {
                        let mut stdout = io::stdout().lock();
                        RecordView {
                            record: &record,
                            dry_run,
                            leading_blank,
                        }
                        .to_console(&mut stdout, output_mode::console_mode())?;
                        stdout.flush()
                    })?;
                    *printed = true;
                }
            }
            Event::Ambiguous {
                index,
                input,
                source,
                project_name,
                version,
                candidates,
            } => {
                ambiguous.push(selector::AmbiguousMatch {
                    index,
                    input,
                    source,
                    project_name,
                    version,
                    candidates,
                });
            }
            Event::ItemFailed {
                index,
                input,
                error,
            } => {
                if format == OutputFormat::Json {
                    let inner = error.into_inner();
                    crate::logging::record_error(&inner);
                    json_items.insert(
                        index,
                        ItemEntry {
                            index: index + 1,
                            input,
                            outcome: ItemOutcome::Failed(crate::diagnostics::to_error_json(&inner)),
                        },
                    );
                } else {
                    progress.report(error.as_inner());
                }
            }
            Event::InstallNotices {
                required_dependencies: reqs,
                duplicate_modids: dups,
            } => {
                required_dependencies.extend(reqs);
                duplicate_modids.extend(dups);
            }
            Event::Done {
                succeeded, failed, ..
            } => {
                completion = Some((succeeded, failed));
            }
        }
    }
    drop(progress);

    let (succeeded, failed) =
        completion.context("mod download stream ended without a completion summary")?;
    Ok(PassSummary {
        destination,
        succeeded,
        failed,
        ambiguous,
        downloaded_filenames,
        completed_projects,
        required_dependencies,
        duplicate_modids,
        json_items,
    })
}
