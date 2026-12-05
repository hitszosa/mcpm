//! Batch remote file listing from `[<source>:]<project>` targets and line-based stdin.

use std::io::{self, Write};

use anyhow::{Context, Result, ensure};
use clap::Args;
use mcpm_backend::{
    config::MirrorOverrides,
    operations::mods::source::{
        Configuration, Description, ProjectTarget, files::Project, server::Context as ServerContext,
    },
};
use mcpm_lib::source::{FilePage, FileQuery, ProjectFile};
use mcpm_rich::rich;

use super::{Channel, SourcesArgs};
use crate::{
    cli::mirror::MirrorArgs,
    help::{self, Help},
};

mod columns;
mod output;
pub(super) mod tui;
pub(in crate::commands) use tui::open_selected;

pub(in crate::commands) fn tui_controls_help() -> mcpm_rich::Rich {
    rich!(
        "
        - `Up`/`Down`/`j`/`k`, `PageUp`/`PageDown`, `Home`/`End` navigate files or detail fields; `Left`/`Right` or `p`/`n` change pages.
        - `Tab` switches between Files and Details; `Enter` toggles full details; `c` copies the selected detail field; `q`/`Esc` quits.
        "
    )
}

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Targets",
        &rich!(
            "
            - Each target accepts `[[<source>:]]<project>`, where `<project>` is a platform project ID or exact slug.
            - Without `<source>:`, configured sources are tried in order until one resolves the project; an explicit `<source>:` locks that source (must be among the active sources).
            - Source requests, pinned files, and pagination run on the selected host (supports `--ssh`).
            "
        ),
    );
    help.section("TUI Controls", &tui_controls_help());
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} mods source files sodium`
            - `{tools} mods source files modrinth:sodium curseforge:238222 -N`
            - `{tools} mods source files --source 'curseforge@KEY' create-steam-n-rails`
            - `printf '%s\\n' create create-steam-n-rails | {tools} mods source files`
            - `{tools} mods source files sodium --selected yaoBL9D9`
            - `{tools} --raw mods source files -H 688231`

            `{tools} mods source files 688231 -l fabric -g 1.21.1 --columns id,filename,dependencies`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [TUI](primary) (terminal default for a single project): interactive file browser.
            - [Console](primary) (`--no-ui`, multiple projects, or explicit `-C`/`--columns`): formatted file list.
            - [Raw](primary) (`--raw` or redirected stdout): tab-separated rows (`-H`/`--headers` adds a header row).
            "
        ),
    );
    help.finish()
}

#[derive(Args)]
#[command(after_help = after_help())]
pub(in crate::commands) struct FilesArgs {
    #[arg(
        value_name = "[SOURCE:]PROJECT",
        num_args = 0..,
        help = help::inline(&rich!(
            "Project targets as `[[<source>:]]<project>`; redirected stdin appends one per line. Multiple projects automatically use list output"
        ))
    )]
    projects: Vec<ProjectTarget>,
    #[command(flatten, next_help_heading = "Query options")]
    sources: SourcesArgs,
    #[command(flatten)]
    mirror: MirrorArgs,
    /// Pin this file above the list, regardless of filters or page (one project only).
    #[arg(long, value_name = "FILE_ID", help_heading = "Query options")]
    selected: Option<String>,
    /// Filter files by Minecraft version.
    #[arg(short = 'g', long, help_heading = "Query options")]
    game_version: Option<String>,
    #[arg(
        short = 'l',
        long,
        visible_alias = "loaders",
        value_delimiter = ',',
        help_heading = "Query options",
        help = help::inline(&rich!(
            "Match any loader, e.g. `forge,fabric`; repeat or separate with commas"
        ))
    )]
    loader: Vec<String>,
    /// Filter by release channel before pagination.
    #[arg(long, value_enum, help_heading = "Query options")]
    release_type: Option<Channel>,
    /// Number of matching files to skip for each project.
    #[arg(long, default_value_t = 0, help_heading = "Query options")]
    offset: u64,
    #[arg(
        long,
        value_parser = clap::value_parser!(u32).range(1..),
        help_heading = "Query options",
        help = help::inline(&rich!(
            "Maximum matching files per project, newest first (default: [20](primary) from `sources.toml`)"
        ))
    )]
    limit: Option<u32>,
    /// Disable interactive browsing and print numbered file summaries.
    #[arg(short = 'N', long, help_heading = "Mode options")]
    no_ui: bool,
    /// Include one header row in Raw TSV output; ignored by Console and TUI.
    #[arg(short = 'H', long, help_heading = "Output options")]
    headers: bool,
    #[command(flatten, next_help_heading = "Output options")]
    columns: columns::ColumnArgs,
}

impl std::fmt::Debug for FilesArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilesArgs")
            .field("sources", &self.sources)
            .finish_non_exhaustive()
    }
}

struct PreparedFiles {
    sources: Vec<(Configuration, Description)>,
    mirror_overrides: MirrorOverrides,
    projects: Vec<ProjectTarget>,
    selected: Option<String>,
    query: FileQuery,
    no_ui: bool,
    headers: bool,
    columns: columns::ColumnArgs,
}

impl FilesArgs {
    /// Validates targets, stdin lines, and selected sources locally before opening any Executor.
    fn prepare(mut self) -> Result<PreparedFiles> {
        for line in crate::commands::stdin::lines()? {
            let value = line.trim();
            let target: ProjectTarget = value
                .parse()
                .with_context(|| format!("invalid project target from stdin {value:?}"))?;
            self.projects.push(target);
        }
        ensure!(
            !self.projects.is_empty(),
            "provide project IDs or slugs as arguments or one per stdin line"
        );
        ensure!(
            self.selected.is_none() || self.projects.len() == 1,
            "--selected requires exactly one project"
        );
        let described = self.sources.selected_described()?;
        let mirror_overrides = self.mirror.mirror_overrides()?;
        for target in &self.projects {
            target.validate()?;
            SourcesArgs::ensure_selected_source(&described, target.source.as_deref(), &target.raw)?;
        }
        let sources_config = &crate::config::get().sources;
        let limit = self.limit.unwrap_or(sources_config.query.page_limit);
        let query = FileQuery {
            version: None,
            game_versions: self.game_version.into_iter().collect(),
            loaders: self
                .loader
                .into_iter()
                .map(|loader| loader.to_ascii_lowercase())
                .collect(),
            release_type: self.release_type.map(Into::into),
            offset: self.offset,
            limit,
        };
        Ok(PreparedFiles {
            sources: described,
            mirror_overrides,
            projects: self.projects,
            selected: self.selected,
            query,
            no_ui: self.no_ui,
            headers: self.headers,
            columns: self.columns,
        })
    }
}

pub(in crate::commands) fn run(args: FilesArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    let prepared = args.prepare()?;
    let runtime = crate::commands::execution::Runtime::new()?;
    let (executor, _, _) = runtime.block_on(ssh.create_executor(None))?;
    run_prepared(prepared, &executor, None)
}

pub(in crate::commands) fn run_server(
    args: FilesArgs,
    server_path: std::path::PathBuf,
    make_context: impl FnOnce(std::path::PathBuf) -> ServerContext,
    ssh: crate::ssh::SshArgs,
) -> Result<()> {
    let prepared = args.prepare()?;
    let runtime = crate::commands::execution::Runtime::new()?;
    let (executor, path, _) = runtime.block_on(ssh.create_executor(Some(server_path)))?;
    let context = make_context(path.expect("server source path"));
    run_prepared(prepared, &executor, Some(context))
}

fn run_prepared(
    prepared: PreparedFiles,
    executor: &mcpm_exec::service::Executor,
    server: Option<ServerContext>,
) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let _guard = runtime.enter();
    let mut failed = 0;
    let interactive = !prepared.no_ui
        && !prepared.columns.is_explicit()
        && prepared.projects.len() == 1
        && crate::terminal::stdout_is_tty()
        && crate::terminal::stderr_is_tty();
    let configs: Vec<Configuration> = prepared
        .sources
        .iter()
        .map(|(configuration, _)| configuration.clone())
        .collect();
    let mut projects = Vec::new();
    let mut winning_source = None;
    let mut selected_file = None;
    let mut output = io::stdout().lock();
    let mut wrote_headers = false;
    for target in prepared.projects {
        let progress = super::progress::Progress::new(format!(
            "Resolving project {}...",
            crate::display::style::text(&target.raw)
        ));
        let result = runtime.block_on(super::config::files(
            executor,
            &configs,
            Project::Target(target.clone()),
            &prepared.query,
            prepared.selected.clone(),
            server.as_ref(),
            &prepared.mirror_overrides,
        ));
        drop(progress);
        match result {
            Ok(result) => {
                let (reference, page, selected) = (result.project, result.page, result.selected);
                if interactive {
                    winning_source = prepared
                        .sources
                        .iter()
                        .find(|(_, desc)| desc.id == reference.source)
                        .map(|(configuration, _)| configuration.clone());
                    projects.push((target.raw, reference, page));
                    selected_file = selected;
                } else {
                    if !wrote_headers {
                        output::write_headers(
                            &mut output,
                            &prepared.columns.selected(),
                            prepared.headers,
                        )?;
                        wrote_headers = true;
                    }
                    output::write_files(
                        &mut output,
                        &reference,
                        &page,
                        selected.as_ref(),
                        &prepared.columns,
                    )?;
                }
            }
            Err(error) => {
                crate::diagnostics::error(
                    &error.context(format!("failed to list files for project {:?}", target.raw)),
                );
                failed += 1;
            }
        }
    }
    output.flush()?;
    drop(output);
    if interactive && !projects.is_empty() {
        let source = winning_source
            .context("resolved project source did not match any selected source configuration")?;
        tui::run(
            executor,
            &source,
            &runtime,
            prepared.query,
            projects,
            selected_file,
            server.as_ref(),
            &prepared.mirror_overrides,
        )?;
    }
    ensure!(failed == 0, "failed to list files for {failed} project(s)");
    Ok(())
}

/// Keeps provider pagination and numbering intact while hiding the pinned file.
fn other_files<'a>(
    page: &'a FilePage,
    selected: Option<&'a ProjectFile>,
) -> impl Iterator<Item = (usize, &'a ProjectFile)> {
    page.files.iter().enumerate().filter(move |(_, file)| {
        selected.is_none_or(|selected| file.reference != selected.reference)
    })
}
