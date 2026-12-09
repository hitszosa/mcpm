//! Installs remote mods into a registered modded server's `mods/` directory via `mod.source.download`.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fmt::Write as _,
    io::{self, Write as _},
    path::PathBuf,
};

use anyhow::{Context, Result, anyhow, ensure};
use clap::{Args, ValueEnum, builder::StyledStr};
use console::Term;
use kacco::{
    config::MirrorOverrides,
    operations::mods::source::{
        Configuration,
        download::{
            Download, DownloadItem, DownloadSpec, DuplicateModIdNotice, Event, FileSelector, Input,
            RequiredDependencyNotice, Target,
        },
    },
};
use kacco_exec::service::Executor;
use kacco_lib::source::{FileQuery, ProjectFile, ReleaseType, SourceId, validate_safe_filename};
use kacco_rich::rich;

use crate::{
    cli::mirror::MirrorArgs,
    commands::{CommandOutcome, execution::Runtime, source_support::SourcesArgs, stdin, terminal_input},
    display::{
        size::binary,
        style::{OutputStyle, text},
    },
    help::Help,
    output::{
        self, OUTPUT_OPTIONS_HEADING, OutputFormat, StableLabel, ToConsole,
        server::mods::install::{
            self as install_output, InstallNotices, InstallNoticesView, ItemEntry, ItemOutcome,
            Output as InstallOutput, RecordView, SummaryView,
        },
    },
    progress::Progress,
    ssh::SshArgs,
};

#[derive(Clone, Copy, ValueEnum, Debug)]
enum ReleaseChannel {
    Release,
    Beta,
    Alpha,
}

impl From<ReleaseChannel> for ReleaseType {
    fn from(value: ReleaseChannel) -> Self {
        match value {
            ReleaseChannel::Release => Self::Release,
            ReleaseChannel::Beta => Self::Beta,
            ReleaseChannel::Alpha => Self::Alpha,
        }
    }
}

fn after_help() -> StyledStr {
    let server = &crate::program::roots().server;
    let mut help = Help::new();
    help.section(
        "Targets",
        &rich!(
            "
            - Each target accepts `[<source>:]<project>[@<version> | @file:<file_id>]`, where `<project>` is a platform project ID or exact slug; redirected stdin appends one target per line.
            - By default, installs the newest compatible file; pass `@<version>` (or `--mod-version`) for exact version matching, or `@file:<file_id>` (or `--file-id`) to pin a specific publication.
            "
        ),
    )
    .section(
        "Behavior",
        &rich!(
            "
            - Installs into the registered server's `mods/` directory using its declared loader and Minecraft version. Pass `-g`/`--game-version` to override the Minecraft version filter, `--all-versions` to relax only the Minecraft version filter, or `--name` for a custom filename (single target only).
            - Pass `-n`/`--dry-run` to resolve targets and check filename collisions without creating directories or writing files.
            - After installing, stderr notices report upstream required dependencies omitted from the batch and warn if another enabled `.jar` in `mods/` declares the same top-level mod ID. Supports `--ssh` and registered Remote workspaces.
            "
        ),
    )
    .section(
        "Examples",
        &rich!(
            "
            - `{server} mods install sodium lithium`
            - `{server} mods install sodium@mc1.21.1-0.6.0-fabric --name sodium.jar -n`
            - `{server} mods install curseforge:238222 -s ./my-server`
            - `{server} mods install sodium@file:yaoBL9D9 -f`
            - `printf '%s\\n' sodium lithium | {server} mods install`
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on TTY and non-TTY): install progress, file details, interactive disambiguation on TTYs when an exact version matches multiple files, and a summary; plain uncolored text when redirected.
            - [JSON](primary) (`--json`): JSON object with `destination`, `dry_run`, `summary`, `items` (including per-item errors and ambiguous candidates), and `notices`.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct InstallArgs {
    /// Registered server directory; defaults to the current directory.
    #[arg(short = 's', long = "server", value_name = "PATH", default_value = ".")]
    server: PathBuf,
    /// Disable automatic Minecraft version filtering while still requiring the server's declared loader.
    #[arg(long)]
    all_versions: bool,
    /// Override the server's default Minecraft version filter when no explicit file ID is specified.
    #[arg(short = 'g', long, help_heading = "Query options")]
    game_version: Option<String>,
    /// Custom filename inside the server's mods/ directory (requires exactly one target).
    #[arg(long, value_name = "FILENAME", help_heading = OUTPUT_OPTIONS_HEADING)]
    name: Option<String>,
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
    release_type: Option<ReleaseChannel>,
    /// Replace existing destination files after verifying the downloaded bytes.
    #[arg(short = 'f', long, help_heading = OUTPUT_OPTIONS_HEADING)]
    force: bool,
    /// Resolve targets and validate destination collisions without creating directories or writing files.
    #[arg(short = 'n', long, help_heading = OUTPUT_OPTIONS_HEADING)]
    dry_run: bool,
}

struct PreparedInstall {
    items: Vec<DownloadSpec>,
    sources: Vec<Configuration>,
    mirror_overrides: MirrorOverrides,
    release_type: Option<ReleaseChannel>,
    force: bool,
    dry_run: bool,
    server: PathBuf,
    all_versions: bool,
    game_version: Option<String>,
    filename: Option<String>,
}

impl InstallArgs {
    fn prepare(mut self) -> Result<PreparedInstall> {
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
        if let Some(name) = &self.name {
            ensure!(
                self.projects.len() == 1,
                "--name requires exactly one target"
            );
            validate_safe_filename(name)?;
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
        Ok(PreparedInstall {
            items: self.projects,
            sources,
            mirror_overrides,
            release_type: self.release_type,
            force: self.force,
            dry_run: self.dry_run,
            server: self.server,
            all_versions: self.all_versions,
            game_version: self.game_version,
            filename: self.name,
        })
    }
}

pub(super) fn run(args: InstallArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = output::resolve("mods install", install_output::MODE)?;
    ssh.validate()?;
    let prepared = args.prepare()?;
    let query = FileQuery {
        version: None,
        game_versions: prepared.game_version.into_iter().collect(),
        loaders: Vec::new(),
        release_type: prepared.release_type.map(Into::into),
        offset: 0,
        limit: 1,
    };
    let runtime = Runtime::new()?;
    runtime.block_on(async move {
        let resolved = ssh.connect_workspace(prepared.server).await?;
        let target = Target::ServerMods {
            server: resolved.path.clone(),
            default_version: !prepared.all_versions,
            filename: prepared.filename,
        };
        let fallback_destination = resolved.path.join("mods");
        run_install(
            format,
            prepared.items,
            prepared.sources,
            prepared.mirror_overrides,
            prepared.force,
            prepared.dry_run,
            query,
            target,
            fallback_destination,
            &resolved.executor,
        )
        .await
    })
}

struct AmbiguousMatch {
    index: usize,
    input: String,
    source: SourceId,
    project_name: Option<String>,
    version: String,
    candidates: Vec<ProjectFile>,
}

impl AmbiguousMatch {
    fn exact_target(&self, file: &ProjectFile) -> String {
        format!(
            "{}:{}@file:{}",
            self.source.0, file.reference.project.id.0, file.reference.id.0
        )
    }

    fn project_heading(&self) -> String {
        let project_id = self
            .candidates
            .first()
            .map(|file| file.reference.project.id.0.as_str())
            .unwrap_or(&self.input);
        match &self.project_name {
            Some(name) => format!(
                "{} ({} / {})",
                text(name),
                text(&self.source.0),
                text(project_id)
            ),
            None => format!("{} / {}", text(&self.source.0), text(project_id)),
        }
    }
}

struct PassSummary {
    destination: Option<PathBuf>,
    succeeded: usize,
    failed: usize,
    ambiguous: Vec<AmbiguousMatch>,
    downloaded_filenames: HashSet<String>,
    completed_projects: HashSet<(String, String)>,
    required_dependencies: Vec<RequiredDependencyNotice>,
    duplicate_modids: Vec<DuplicateModIdNotice>,
}

#[allow(clippy::too_many_arguments)]
async fn run_install(
    format: OutputFormat,
    items: Vec<DownloadSpec>,
    sources: Vec<Configuration>,
    mirror_overrides: MirrorOverrides,
    force: bool,
    dry_run: bool,
    query: FileQuery,
    target: Target,
    fallback_destination: PathBuf,
    executor: &Executor,
) -> Result<CommandOutcome> {
    let total_items = items.len();
    let mut results: Vec<Option<ItemEntry>> = (0..total_items).map(|_| None).collect();
    let mut printed = false;

    let first_indices: Vec<usize> = (0..total_items).collect();
    let first = run_pass(
        format,
        dry_run,
        executor,
        Input {
            sources,
            items: items.into_iter().map(DownloadItem::Spec).collect(),
            query: query.clone(),
            target: target.clone(),
            overwrite: force,
            dry_run,
            mirror_overrides: mirror_overrides.clone(),
        },
        &first_indices,
        &mut results,
        &mut printed,
    )
    .await?;

    let destination = first.destination.unwrap_or(fallback_destination);
    let mut succeeded = first.succeeded;
    let mut failed = first.failed;
    let mut unresolved_ambiguous = 0usize;
    let mut downloaded_filenames = first.downloaded_filenames;
    let mut completed_projects = first.completed_projects;
    let mut required_dependencies = first.required_dependencies;
    let mut duplicate_modids = first.duplicate_modids;

    if !first.ambiguous.is_empty() {
        if !output::prompts_enabled() {
            for item in first.ambiguous {
                if format == OutputFormat::Json {
                    let err = anyhow!("multiple files match version {:?}", item.version);
                    crate::logging::record_error(&err);
                    results[item.index] = Some(ItemEntry {
                        index: item.index + 1,
                        input: item.input,
                        outcome: ItemOutcome::Ambiguous {
                            source: item.source,
                            project_name: item.project_name,
                            version: item.version,
                            candidates: item.candidates,
                            error: crate::diagnostics::to_error_json(&err),
                        },
                    });
                } else {
                    let err = ambiguous_error(&item);
                    crate::diagnostics::error(&err);
                }
                unresolved_ambiguous += 1;
            }
        } else {
            let directory_mode = matches!(&target, Target::ServerMods { filename: None, .. });
            let mut chosen_items = Vec::new();
            let mut second_indices = Vec::new();
            for item in first.ambiguous {
                match select_candidate(&item)? {
                    Some(choice) => {
                        let chosen = item.candidates.into_iter().nth(choice).unwrap();
                        if directory_mode && downloaded_filenames.contains(&chosen.filename) {
                            let err = anyhow!(
                                "duplicate destination filename {:?} within the same install batch for {:?}",
                                chosen.filename,
                                item.input
                            );
                            crate::diagnostics::error(&err);
                            results[item.index] = Some(ItemEntry {
                                index: item.index + 1,
                                input: item.input,
                                outcome: ItemOutcome::Failed(crate::diagnostics::to_error_json(
                                    &err,
                                )),
                            });
                            failed += 1;
                            continue;
                        }
                        if directory_mode {
                            downloaded_filenames.insert(chosen.filename.clone());
                        }
                        second_indices.push(item.index);
                        chosen_items.push(DownloadItem::Resolved {
                            input: item.input,
                            project_name: item.project_name,
                            file: Box::new(chosen),
                        });
                    }
                    None => {
                        let err = anyhow!("selection cancelled for {:?}", item.input);
                        crate::diagnostics::error(&err);
                        results[item.index] = Some(ItemEntry {
                            index: item.index + 1,
                            input: item.input,
                            outcome: ItemOutcome::Failed(crate::diagnostics::to_error_json(&err)),
                        });
                        failed += 1;
                    }
                }
            }
            if !chosen_items.is_empty() {
                let second = run_pass(
                    format,
                    dry_run,
                    executor,
                    Input {
                        sources: Vec::new(),
                        items: chosen_items,
                        query,
                        target,
                        overwrite: force,
                        dry_run,
                        mirror_overrides,
                    },
                    &second_indices,
                    &mut results,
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
    let total_failed = failed + unresolved_ambiguous;

    match format {
        OutputFormat::Json => {
            let ordered_items: Vec<ItemEntry> = results.into_iter().flatten().collect();
            let destination_str = destination.to_string_lossy();
            let view = InstallOutput {
                destination: &destination_str,
                dry_run,
                verb_past: "Installed",
                verb_noun: "install",
                items: &ordered_items,
                notices: Some(InstallNotices {
                    required_dependencies: &merged_required,
                    duplicate_modids: &merged_duplicates,
                }),
            };
            let mut stdout = io::stdout().lock();
            output::json::write_value(&mut stdout, &view)
                .context("failed to write mod install JSON output")?;
            stdout.flush()?;
        }
        OutputFormat::Console => {
            let mut stdout = io::stdout().lock();
            SummaryView {
                verb_past: "Installed",
                verb_noun: "install",
                dry_run,
                succeeded,
                failed: total_failed,
                leading_blank: printed,
            }
            .to_console(&mut stdout, output::console_mode())
            .context("failed to write mod install summary")?;
            stdout.flush()?;

            let mut stderr = io::stderr().lock();
            InstallNoticesView {
                required_dependencies: &merged_required,
                duplicate_modids: &merged_duplicates,
            }
            .to_console(&mut stderr, output::stderr_console_mode())
            .context("failed to write post-install notices")?;
            stderr.flush()?;
        }
        OutputFormat::Tsv | OutputFormat::Tui => {
            unreachable!("mods install does not support {format:?}")
        }
    }

    if total_failed > 0 {
        Ok(CommandOutcome::Exited(1))
    } else {
        Ok(CommandOutcome::Completed)
    }
}

async fn run_pass(
    format: OutputFormat,
    dry_run: bool,
    executor: &Executor,
    input: Input,
    index_map: &[usize],
    results: &mut [Option<ItemEntry>],
    printed: &mut bool,
) -> Result<PassSummary> {
    let total = input.items.len();
    let mut stream = executor.call::<Download>(input).await?;
    let progress = Progress::new("Preparing mod install...", "Installing mods");
    let mut destination = None;
    let mut item_total = total;
    let mut ambiguous = Vec::new();
    let mut downloaded_filenames = HashSet::new();
    let mut completed_projects = HashSet::new();
    let mut required_dependencies = Vec::new();
    let mut duplicate_modids = Vec::new();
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
                let original_index = index_map.get(index).copied().unwrap_or(index);
                downloaded_filenames.insert(record.filename.clone());
                completed_projects.insert((
                    record.source.0.clone(),
                    record.reference.project.id.0.clone(),
                ));
                if format == OutputFormat::Console {
                    let leading_blank = *printed;
                    progress.suspend(|| {
                        let mut stdout = io::stdout().lock();
                        RecordView {
                            record: &record,
                            dry_run,
                            leading_blank,
                        }
                        .to_console(&mut stdout, output::console_mode())?;
                        stdout.flush()
                    })?;
                    *printed = true;
                }
                if original_index < results.len() {
                    results[original_index] = Some(ItemEntry {
                        index: original_index + 1,
                        input: record.input.clone(),
                        outcome: ItemOutcome::Completed(record),
                    });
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
                let original_index = index_map.get(index).copied().unwrap_or(index);
                ambiguous.push(AmbiguousMatch {
                    index: original_index,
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
                let original_index = index_map.get(index).copied().unwrap_or(index);
                let inner = error.into_inner();
                if format == OutputFormat::Json {
                    crate::logging::record_error(&inner);
                } else {
                    progress.report(&inner);
                }
                if original_index < results.len() {
                    results[original_index] = Some(ItemEntry {
                        index: original_index + 1,
                        input,
                        outcome: ItemOutcome::Failed(crate::diagnostics::to_error_json(&inner)),
                    });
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
        completion.context("mod install stream ended without a completion summary")?;
    Ok(PassSummary {
        destination,
        succeeded,
        failed,
        ambiguous,
        downloaded_filenames,
        completed_projects,
        required_dependencies,
        duplicate_modids,
    })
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

fn select_candidate(item: &AmbiguousMatch) -> Result<Option<usize>> {
    let term = Term::stdout();
    let style = OutputStyle::new();
    term.write_line("")?;
    term.write_line(&format!(
        "Multiple files match version {} for {}:",
        style.secondary(text(&item.version)),
        style.primary(item.project_heading())
    ))?;
    for (index, file) in item.candidates.iter().enumerate() {
        let release = file.release_type.stable_label();
        let loaders = if file.loaders.is_empty() {
            "-".to_owned()
        } else {
            file.loaders
                .iter()
                .map(|loader| style.loader(loader, &text(loader)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let game_versions = if file.game_versions.is_empty() {
            "-".to_owned()
        } else {
            file.game_versions.join(", ")
        };
        term.write_line(&format!(
            "{}. {}",
            index + 1,
            style.primary(text(&file.filename))
        ))?;
        term.write_line(&format!("   Name: {}", text(&file.name)))?;
        term.write_line(&format!(
            "   Release: {} · Loaders: {} · MC: {} · Size: {}",
            release,
            loaders,
            text(&game_versions),
            binary(u128::from(file.size))
        ))?;
        term.write_line(&format!(
            "   Exact target: {}",
            style.code(text(&item.exact_target(file)))
        ))?;
        term.write_line("")?;
    }
    loop {
        term.write_str(&format!(
            "Select 1-{} (Enter/Esc/EOF cancels): ",
            item.candidates.len()
        ))?;
        let Some(answer) = terminal_input::read_line(&term, |ch| ch.is_ascii_digit())
            .context("failed to read mod file selection")?
        else {
            return Ok(None);
        };
        if answer.is_empty() {
            return Ok(None);
        }
        if let Ok(index) = answer.parse::<usize>()
            && (1..=item.candidates.len()).contains(&index)
        {
            return Ok(Some(index - 1));
        }
        term.write_line(
            &style.warning("Please enter a candidate number, or press Enter to cancel."),
        )?;
    }
}

fn ambiguous_error(item: &AmbiguousMatch) -> anyhow::Error {
    let mut message = format!(
        "multiple files match version {:?} for {} (input {:?}); specify an exact file ID:",
        item.version,
        item.project_heading(),
        item.input
    );
    for (index, file) in item.candidates.iter().enumerate() {
        let release = file.release_type.stable_label();
        let loaders = if file.loaders.is_empty() {
            "-".to_owned()
        } else {
            file.loaders.join(",")
        };
        let game_versions = if file.game_versions.is_empty() {
            "-".to_owned()
        } else {
            file.game_versions.join(",")
        };
        let _ = write!(
            message,
            "\n  {}. {} ({}, loaders: {}, mc: {}, {} bytes) -> {}",
            index + 1,
            text(&file.filename),
            release,
            text(&loaders),
            text(&game_versions),
            file.size,
            text(&item.exact_target(file))
        );
    }
    anyhow!(message)
}
