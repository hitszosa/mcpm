//! Remote search arguments, multi-source configuration, and output dispatch.

use std::io::{self, Write};

use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use mcpm_backend::operations::mods::source::{
    Configuration, Description, server::Context as ServerContext,
};
use mcpm_lib::source::{SearchQuery, SearchSort};

use super::SourcesArgs;
use crate::terminal;

mod columns;
mod expression;
mod output;
mod tui;
mod versions;

#[derive(Args)]
#[command(after_help = format!("{}\n\n{}", expression::HELP, ui_help()))]
pub(in crate::commands) struct SearchArgs {
    /// Keywords followed by optional @version/@loader filters; quote the expression.
    #[arg(value_name = "QUERY")]
    query: Option<String>,
    #[command(flatten)]
    sources: SourcesArgs,
    /// Filter projects by Minecraft version.
    #[arg(short = 'g', long)]
    game_version: Option<String>,
    /// Loader identifier, e.g. forge, neoforge, fabric, or quilt.
    #[arg(short = 'l', long)]
    loader: Option<String>,
    /// Sort order; "default" uses the selected source's own default ordering.
    #[arg(long, value_enum)]
    sort: Option<Sort>,
    /// Number of projects to skip.
    #[arg(long, default_value_t = 0)]
    offset: u64,
    /// Results per page (CurseForge: 1..=50, Modrinth: 1..=100).
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=100))]
    limit: Option<u32>,
    /// Disable the interactive TUI and print a project list.
    #[arg(short = 'N', long)]
    no_ui: bool,
    /// Include one header row in Raw TSV output; ignored by Console and TUI.
    #[arg(short = 'H', long)]
    headers: bool,
    #[command(flatten)]
    columns: columns::ColumnArgs,
}

impl std::fmt::Debug for SearchArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchArgs")
            .field("sources", &self.sources)
            .finish_non_exhaustive()
    }
}

struct PreparedSearch {
    sources: Vec<(Configuration, Description)>,
    defaults: SearchQuery,
    expression: String,
    parsed: expression::Expression,
    offset: u64,
    no_ui: bool,
    headers: bool,
    columns: columns::ColumnArgs,
}

impl SearchArgs {
    fn prepare(self) -> Result<PreparedSearch> {
        let sources = self.sources.selected_described()?;
        let sources_config = &crate::config::get().sources;
        let default_sort = match sources_config
            .query
            .search_sort
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "default" => Sort::Default,
            "updated" => Sort::Updated,
            "newest" => Sort::Newest,
            _ => Sort::Downloads,
        };
        let expression = self.query.unwrap_or_default();
        let parsed = expression::Expression::parse(&expression)?;
        let defaults = SearchQuery {
            game_versions: self.game_version.into_iter().collect(),
            loaders: self
                .loader
                .into_iter()
                .map(|loader| loader.to_ascii_lowercase())
                .collect(),
            sort: self.sort.unwrap_or(default_sort).into(),
            limit: self.limit.unwrap_or(sources_config.query.page_limit),
            ..Default::default()
        };
        Ok(PreparedSearch {
            sources,
            defaults,
            expression,
            parsed,
            offset: self.offset,
            no_ui: self.no_ui,
            headers: self.headers,
            columns: self.columns,
        })
    }
}

pub(in crate::commands) fn run(args: SearchArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    let prepared = args.prepare()?;
    let runtime = crate::commands::execution::Runtime::new()?;
    let (executor, _, _) = runtime.block_on(ssh.create_executor(None))?;
    run_prepared(prepared, &executor, None)
}

pub(in crate::commands) fn run_server(
    args: SearchArgs,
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
    prepared: PreparedSearch,
    executor: &mcpm_exec::service::Executor,
    server: Option<ServerContext>,
) -> Result<()> {
    let query_server = prepared.parsed.server_context(server.as_ref());
    let mut query = prepared.parsed.apply(&prepared.defaults);
    query.offset = prepared.offset;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("failed to create source search runtime")?;
    let configs: Vec<Configuration> = prepared
        .sources
        .iter()
        .map(|(configuration, _)| configuration.clone())
        .collect();
    let progress = super::progress::Progress::new("Searching projects...");
    let results = runtime
        .block_on(super::config::search(
            executor,
            &configs,
            &query,
            query_server.as_ref(),
        ))
        .context("mod source search failed")?;
    drop(progress);
    ensure!(
        results.len() == prepared.sources.len(),
        "unexpected source search result count"
    );

    let interactive = !prepared.no_ui
        && !prepared.columns.is_explicit()
        && terminal::stdout_is_tty()
        && terminal::stderr_is_tty();
    if interactive {
        let any_success = results.iter().any(|entry| entry.result.is_ok());
        if !any_success {
            for entry in results {
                if let Err(error) = entry.result {
                    crate::diagnostics::error(&error.into_inner());
                }
            }
            anyhow::bail!("mod source search failed for all selected sources");
        }
        let initial: Vec<_> = prepared
            .sources
            .into_iter()
            .zip(results)
            .map(|((configuration, description), entry)| tui::InitialSource {
                configuration,
                description,
                result: entry.result.map_err(|error| error.into_inner()),
            })
            .collect();
        return tui::run(
            executor,
            &runtime,
            tui::RunConfig {
                defaults: prepared.defaults,
                expression: prepared.expression,
                query,
                server: server.as_ref(),
                query_server,
            },
            initial,
        );
    }

    let formatted = terminal::stdout_is_tty();
    let columns = prepared.columns.selected(!formatted);
    let mut stdout = io::stdout().lock();
    if results.iter().any(|entry| entry.result.is_ok()) {
        output::write_headers(&mut stdout, &columns, prepared.headers)?;
    }
    let multiple = prepared.sources.len() > 1;
    let mut failed = 0usize;
    let mut wrote_section = false;
    for ((_, description), entry) in prepared.sources.iter().zip(results) {
        match entry.result {
            Ok(page) => {
                if formatted && multiple {
                    output::write_source_heading(
                        &mut stdout,
                        &description.id.0,
                        description.display_name(),
                        &page,
                        !wrote_section,
                    )
                    .context("failed to write source search heading")?;
                    wrote_section = true;
                }
                output::write_page(&mut stdout, &page, &columns)
                    .context("failed to write source search results")?;
            }
            Err(error) => {
                crate::diagnostics::error(&error.into_inner());
                failed += 1;
            }
        }
    }
    stdout
        .flush()
        .context("failed to flush source search results")?;
    ensure!(
        failed == 0,
        "mod source search failed for {failed} source(s)"
    );
    Ok(())
}

#[derive(Clone, Copy, ValueEnum, Debug)]
enum Sort {
    /// Use the selected source's own default ordering.
    Default,
    /// Highest total download count first.
    Downloads,
    /// Most recently updated first.
    Updated,
    /// Most recently created first (Modrinth only).
    Newest,
}

impl From<Sort> for SearchSort {
    fn from(value: Sort) -> Self {
        match value {
            Sort::Default => Self::SourceDefault,
            Sort::Downloads => Self::Downloads,
            Sort::Updated => Self::Updated,
            Sort::Newest => Self::Newest,
        }
    }
}

fn ui_help() -> String {
    format!(
        r#"Modes: TUI (default in terminals), Console (--no-ui), Raw (--raw or redirected stdout); Remote supported through --ssh.

Quote the whole expression as one shell argument. Omit QUERY to browse.
Without --source/--sources, configured default sources are queried independently without merging results.
Use -g/--game-version and -l/--loader for default compatibility filters, and -H/--headers for a Raw TSV header row.
Source requests, version catalogs and file browsing use the selected execution host.

TUI: / edits the top search field; Enter submits, Esc discards edits.
Value suggestions: Up/Down selects, Enter/Tab inserts, Esc closes; Enter again searches.
Loader suggestions: Forge, NeoForge, Fabric. Versions load independently for each source tab.
Version catalogs are cached per source for this session; Ctrl-R retries failed loads.
[/] or 1-9 switches source tabs (each keeps independent pagination). Tab switches Search / Results / Details. Enter on a result opens files on that source.
Syntax errors show a column and keep previous results.
Details: Up/Down selects a field, c copies its full value, Enter expands/collapses.

Examples:
  {tools} mods source search create
  {tools} mods source search 'create @version 1.20.1 @loader fabric'
  {tools} mods source search 'create @loader (forge | neoforge)' --source curseforge
  {tools} mods source search '@version * @loader *' --sources modrinth,curseforge
  {tools} mods source search create --source 'curseforge@KEY'
  {tools} mods source search create -g 1.20.1 -l fabric
  {tools} mods source search --sort default
  {tools} mods source search create -N -C IONP
  {tools} --raw mods source search create -H --limit 10"#,
        tools = crate::program::roots().tools
    )
}
