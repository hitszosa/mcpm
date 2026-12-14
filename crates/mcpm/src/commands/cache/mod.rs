//! Cache CLI flows over Executor; file operations and provider requests run on Host.

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::Result;
use clap::{Args, Subcommand};
use kacco::operations::cache::CacheInput;
use kacco_exec::service::Executor;
use kacco_lib::local::cache::mods::ModsCacheSelection;
use kacco_rich::rich;
use tokio::sync::OnceCell;

use crate::{
    commands::{CommandOutcome, execution::Runtime},
    help::{self, Help},
    output::{self, OutputFormat},
    ssh::SshArgs,
};

mod batch;
mod columns;
mod export;
mod import;
mod info;
mod init;
mod input;
mod list;
mod rebuild_index;
mod refresh;
mod remove;
mod verify;

/// Categorized subcommand layout for `cache --help`.
const HELP_GROUPS: help::SubcommandGroups = &[
    ("Storage", &["init", "import", "export", "remove"]),
    ("Inspection", &["list", "info"]),
    ("Maintenance", &["refresh", "verify", "rebuild-index"]),
    ("Other", &["help"]),
];

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Cache Location & Remote",
        &rich!(
            "
            - Default directory: `~/.mcpm/cache/mods` on the selected host (configurable in `backend/cache.toml`).
            - `--ssh` runs cache operations, metadata refresh, and source requests on the remote host; `import` and `export` paths belong to the selected host.
            - `import` stores content only; `list` and `info` read saved metadata without identifying or querying sources; `verify` checks content only; `export` never overwrites or creates parent directories. No automatic eviction is performed.
            "
        ),
    );
    help.section(
        "Stash Protection",
        &rich!(
            "
            - [Commands that modify a server stash cache are refused](warning), including `verify --autoremove`, because snapshots depend on their contents.
            - Pass `--no-protect-stash` to bypass this guard; read-only `list`, `info`, `verify`, and `export` remain available.
            - `remove --all` requires confirmation; pass `--yes` in non-interactive or machine output mode.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - Query and verification commands (`list`, `info`, `verify`): [Console](primary) (terminal default), [TSV](primary) (redirected stdout default, or `--tsv`), and [JSON](primary) (`--json`), with `-H`/`--headers` and `--columns`/`--column`.
            - Write and maintenance commands (`init`, `import`, `refresh`, `export`, `remove`, `rebuild-index`): [Console](primary) (terminal and redirected default; plain without ANSI when redirected) and [JSON](primary) (`--json`).
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(defer(|cmd| help::Layout::new().subcommands(HELP_GROUPS).footer(after_help()).apply(cmd)))]
pub(crate) struct CacheArgs {
    #[arg(
        long,
        global = true,
        value_name = "PATH",
        help_heading = "Cache options",
        help = help::inline(&rich!(
            "Cache root (default: `~/.mcpm/cache/mods`); explicit directories must already be initialized"
        ))
    )]
    directory: Option<PathBuf>,
    #[arg(
        long,
        global = true,
        help_heading = "Cache options",
        help = help::inline(&rich!(
            "Allow modifying a server's stash cache ([can make stashes unusable](warning))"
        ))
    )]
    no_protect_stash: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Initialize a missing or empty cache directory (Console, JSON).
    Init(init::InitArgs),
    /// Import content without calculating meta or ident (Console, JSON).
    Import(import::ImportArgs),
    /// List BLAKE3 IDs or selected cache columns (Console, TSV, JSON).
    List(list::ListArgs),
    /// Inspect cached content and named metadata (Console, TSV, JSON).
    Info(info::InfoArgs),
    /// Refresh meta or ident metadata (Console, JSON).
    Refresh(refresh::RefreshArgs),
    /// Verify cached content without reading metadata (Console, TSV, JSON).
    Verify(verify::VerifyArgs),
    /// Export one object's bytes to multiple destinations (Console, JSON).
    Export(export::ExportArgs),
    /// Remove selected or all cache-owned names; exported hard links remain (Console, JSON).
    Remove(remove::RemoveArgs),
    /// Rebuild the optional imohash lookup index (Console, JSON).
    RebuildIndex(rebuild_index::RebuildIndexArgs),
}

pub(crate) fn run(args: CacheArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let (command_name, mode) = match &args.command {
        Command::Init(_) => ("cache init", output::cache::init::MODE),
        Command::Import(_) => ("cache import", output::cache::import::MODE),
        Command::List(_) => ("cache list", output::cache::list::MODE),
        Command::Info(_) => ("cache info", output::cache::info::MODE),
        Command::Refresh(refresh) => (refresh.command_name(), output::cache::refresh::MODE),
        Command::Verify(_) => ("cache verify", output::cache::verify::MODE),
        Command::Export(_) => ("cache export", output::cache::export::MODE),
        Command::Remove(_) => ("cache remove", output::cache::remove::MODE),
        Command::RebuildIndex(_) => ("cache rebuild-index", output::cache::rebuild_index::MODE),
    };
    let format = output::resolve(command_name, mode)?;
    let selection = match args.directory {
        Some(path) => ModsCacheSelection::Directory { path },
        None => ModsCacheSelection::Default,
    };
    let mut out = io::stdout().lock();
    let command = args.command;
    let target = if ssh.is_requested() {
        match ssh.destination() {
            Some(destination) => format!(
                "remote host \"{}\"",
                crate::display::style::text(&destination)
            ),
            None => "the selected remote host".into(),
        }
    } else {
        "this computer".into()
    };
    let context = Context {
        cache: CacheInput {
            selection,
            no_protect_stash: args.no_protect_stash,
        },
        format,
        target,
        ssh,
        executor: OnceCell::new(),
    };
    Runtime::new()?.block_on(async {
        let outcome = match command {
            Command::Init(args) => init::run(args, &context, &mut out).await?,
            Command::Import(args) => import::run(args, &context, &mut out).await?,
            Command::List(args) => list::run(args, &context, &mut out).await?,
            Command::Info(args) => info::run(args, &context, &mut out).await?,
            Command::Verify(args) => verify::run(args, &context, &mut out).await?,
            Command::Export(args) => export::run(args, &context, &mut out).await?,
            Command::Remove(args) => remove::run(args, &context, &mut out).await?,
            Command::RebuildIndex(args) => rebuild_index::run(args, &context, &mut out).await?,
            Command::Refresh(args) => refresh::run(args, &context, &mut out).await?,
        };
        out.flush()?;
        Ok(outcome)
    })
}

/// Resolve execution only after each leaf has validated its input; reuse one connection.
struct Context {
    cache: CacheInput,
    format: OutputFormat,
    target: String,
    ssh: SshArgs,
    executor: OnceCell<Executor>,
}
impl Context {
    async fn executor(&self) -> Result<&Executor> {
        self.executor
            .get_or_try_init(|| async {
                let (executor, _, _) = self.ssh.create_executor(None).await?;
                Ok(executor)
            })
            .await
    }
}
