//! Remote search arguments, multi-source configuration, and output dispatch.

use std::io::{self, Write};

use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use kacco::{
    config::MirrorOverrides,
    operations::mods::source::{Configuration, Description, server::Context as ServerContext},
};
use kacco_lib::source::{SearchQuery, SearchSort};
use kacco_rich::rich;

use super::SourcesArgs;
use crate::{
    cli::mirror::MirrorArgs,
    commands::CommandOutcome,
    help::{self, Help},
    output::{
        self as output_mode, OUTPUT_OPTIONS_HEADING, OutputFormat, render_table,
        shared::source::search as search_contract,
    },
};

mod columns;
mod expression;
mod tui;
mod versions;

#[derive(Args)]
#[command(after_help = after_help())]
pub(in crate::commands) struct SearchArgs {
    #[arg(
        value_name = "QUERY",
        help = help::inline(&rich!(
            "Keywords followed by optional `@version`/`@loader` filters; quote the expression"
        ))
    )]
    query: Option<String>,
    #[command(flatten, next_help_heading = "Query options")]
    sources: SourcesArgs,
    #[command(flatten)]
    mirror: MirrorArgs,
    /// Filter projects by Minecraft version.
    #[arg(short = 'g', long, help_heading = "Query options")]
    game_version: Option<String>,
    #[arg(
        short = 'l',
        long,
        help_heading = "Query options",
        help = help::inline(&rich!(
            "Loader identifier, e.g. `forge`, `neoforge`, `fabric`, or `quilt`"
        ))
    )]
    loader: Option<String>,
    #[arg(
        long,
        value_enum,
        help_heading = "Query options",
        help = help::inline(&rich!(
            "Sort order (default: [downloads](primary) from `sources.toml`); `default` uses each source's own ordering"
        ))
    )]
    sort: Option<Sort>,
    /// Number of projects to skip.
    #[arg(long, default_value_t = 0, help_heading = "Query options")]
    offset: u64,
    #[arg(
        long,
        value_parser = clap::value_parser!(u32).range(1..=100),
        help_heading = "Query options",
        help = help::inline(&rich!(
            "Results per page (default: [20](primary) from `sources.toml`; CurseForge: `1..=50`, Modrinth: `1..=100`)"
        ))
    )]
    limit: Option<u32>,
    /// Include one header row in TSV output; ignored by Console, TUI, and JSON.
    #[arg(short = 'H', long, help_heading = OUTPUT_OPTIONS_HEADING)]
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
    mirror_overrides: MirrorOverrides,
    defaults: SearchQuery,
    expression: String,
    parsed: expression::Expression,
    offset: u64,
    headers: bool,
    columns: columns::ColumnArgs,
}

impl SearchArgs {
    fn prepare(self) -> Result<PreparedSearch> {
        let sources = self.sources.selected_described()?;
        let mirror_overrides = self.mirror.mirror_overrides()?;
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
            mirror_overrides,
            defaults,
            expression,
            parsed,
            offset: self.offset,
            headers: self.headers,
            columns: self.columns,
        })
    }
}

pub(in crate::commands) fn run(
    args: SearchArgs,
    ssh: crate::ssh::SshArgs,
) -> Result<CommandOutcome> {
    let format = resolve_format(args.columns.is_explicit())?;
    let prepared = args.prepare()?;
    let runtime = crate::commands::execution::Runtime::new()?;
    let (executor, _, _) = runtime.block_on(ssh.create_executor(None))?;
    run_prepared(format, prepared, &executor, None)
}

pub(in crate::commands) fn run_server(
    args: SearchArgs,
    server_path: std::path::PathBuf,
    make_context: impl FnOnce(std::path::PathBuf) -> ServerContext,
    ssh: crate::ssh::SshArgs,
) -> Result<CommandOutcome> {
    let format = resolve_format(args.columns.is_explicit())?;
    let prepared = args.prepare()?;
    let runtime = crate::commands::execution::Runtime::new()?;
    let resolved = runtime.block_on(ssh.connect_workspace(server_path))?;
    let context = make_context(resolved.path);
    run_prepared(format, prepared, &resolved.executor, Some(context))
}

fn resolve_format(explicit_columns: bool) -> Result<OutputFormat> {
    Ok(output_mode::resolve(
        "mods source search",
        search_contract::mode(explicit_columns),
    )?)
}

fn run_prepared(
    format: OutputFormat,
    prepared: PreparedSearch,
    executor: &kacco_exec::service::Executor,
    server: Option<ServerContext>,
) -> Result<CommandOutcome> {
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
            &prepared.mirror_overrides,
        ))
        .context("mod source search failed")?;
    drop(progress);
    ensure!(
        results.len() == prepared.sources.len(),
        "unexpected source search result count"
    );

    if format == OutputFormat::Tui {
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
        tui::run(
            executor,
            &runtime,
            tui::RunConfig {
                defaults: prepared.defaults,
                expression: prepared.expression,
                query,
                server: server.as_ref(),
                query_server,
                mirror_overrides: prepared.mirror_overrides,
            },
            initial,
        )?;
        return Ok(CommandOutcome::Completed);
    }

    let mut failed = 0usize;
    let mut entries = Vec::with_capacity(prepared.sources.len());
    for ((_, description), entry) in prepared.sources.iter().zip(&results) {
        let outcome = match &entry.result {
            Ok(page) => search_contract::SourceOutcome::Ok(page),
            Err(error) => {
                failed += 1;
                if format == OutputFormat::Json {
                    crate::logging::record_error(error.as_inner());
                }
                search_contract::SourceOutcome::Err(crate::diagnostics::to_error_json(
                    error.as_inner(),
                ))
            }
        };
        entries.push(search_contract::SourceEntry {
            source_id: &description.id.0,
            display_name: description.display_name(),
            outcome,
        });
    }

    let console_columns = prepared.columns.selected(false);
    let tsv_columns = prepared.columns.selected(true);
    let report = search_contract::Output {
        query: &query.query,
        offset: query.offset,
        limit: query.limit,
        sources: entries,
        console_columns: &console_columns,
        explicit_columns: prepared.columns.is_explicit(),
    };

    let mut stdout = io::stdout().lock();
    render_table(
        &mut stdout,
        &report,
        format,
        &tsv_columns,
        prepared.headers,
    )
    .context("failed to write source search results")?;
    stdout
        .flush()
        .context("failed to flush source search results")?;

    if format == OutputFormat::Json {
        return Ok(if failed > 0 {
            CommandOutcome::Exited(1)
        } else {
            CommandOutcome::Completed
        });
    }

    for entry in results {
        if let Err(error) = entry.result {
            crate::diagnostics::error(&error.into_inner());
        }
    }
    ensure!(
        failed == 0,
        "mod source search failed for {failed} source(s)"
    );
    Ok(CommandOutcome::Completed)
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

pub(in crate::commands) fn expression_help() -> kacco_rich::Rich {
    expression::help_rich()
}

pub(in crate::commands) fn tui_controls_help() -> kacco_rich::Rich {
    rich!(
        "
        - `/` edits the search field; `Enter` submits, `Esc` discards edits. Syntax errors highlight the column and keep previous results.
        - Value suggestions: `Up`/`Down` selects, `Enter`/`Tab` inserts, `Esc` closes; `Enter` again searches. Loader suggestions cover Forge, NeoForge, and Fabric; version catalogs load per source tab and stay cached while the TUI is open (`Ctrl-R` retries failed loads).
        - `[[`/`]]` or `1`-`9` switches source tabs (each keeps independent pagination); `Tab` switches Search, Results, and Details; `Enter` on a result opens files on that source (`Esc` returns).
        - Details pane: `Up`/`Down` selects a field, `c` copies its full value, `Enter` expands or collapses.
        "
    )
}

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section("Search Expression", &expression_help());
    help.section(
        "Query Behavior",
        &rich!(
            "
            - Without `--source`/`--sources`, configured default sources are queried independently without merging results.
            - Source requests, version catalogs, and file browsing run on the selected host (supports `--ssh`).
            "
        ),
    );
    help.section("TUI Controls", &tui_controls_help());
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} mods source search create`
            - `{tools} mods source search 'create @version 1.20.1 @loader fabric'`
            - `{tools} mods source search 'create @loader (forge | neoforge)'`
            - `{tools} mods source search '@version * @loader *'`
            - `{tools} mods source search create --sources modrinth,curseforge`
            - `{tools} mods source search create --source 'curseforge@KEY'`
            - `{tools} mods source search create -g 1.20.1 -l fabric --sort default`
            - `{tools} mods source search create --console -C IONP`
            - `{tools} mods source search create --tsv -H --limit 10`
            - `{tools} mods source search create --json --limit 10`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [TUI](primary) (terminal default): interactive multi-source search and file browser.
            - [Console](primary) (`--console` or explicit `-C`/`--columns`/`--column`): formatted project list.
            - [TSV](primary) (`--tsv` or redirected stdout): tab-separated rows (`-H`/`--headers` prints column names; `-C`/`--columns`/`--column` select columns).
            - [JSON](primary) (`--json`): JSON object containing query pagination metadata, `sources`, and `items`.
            "
        ),
    );
    help.finish()
}
