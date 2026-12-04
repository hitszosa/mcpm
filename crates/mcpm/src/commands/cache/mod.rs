//! Cache CLI flows over Executor; file operations and provider requests run on Host.

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::Result;
use clap::{Args, Subcommand};
use mcpm_backend::operations::cache::CacheInput;
use mcpm_exec::service::Executor;
use mcpm_lib::local::cache::mods::ModsCacheSelection;
use mcpm_rich::rich;
use tokio::sync::OnceCell;

use crate::{
    commands::execution::Runtime,
    help::{self, Help},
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
pub(crate) const HELP_GROUPS: &[(&str, &[&str])] = &[
    ("Storage", &["init", "import", "export", "remove"]),
    ("Inspection", &["list", "info"]),
    ("Maintenance", &["refresh", "verify", "rebuild-index"]),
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
            - `remove --all` requires confirmation; pass `--yes` in Raw or non-interactive mode.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default) and [Raw](primary) (`--raw` or redirected stdout).
            - Raw `list`, `info`, and storage operations emit TSV; `refresh` succeeds silently.
            "
        ),
    );
    help.finish()
}

pub(crate) fn configure(command: clap::Command) -> clap::Command {
    let styles = crate::theme::get().clap_styles();
    let placeholder = styles.get_placeholder();
    let footer = after_help();
    let template = format!(
        "{{before-help}}{{about-with-newline}}\n{{usage-heading}} {{usage}} {}<COMMAND>{}{{after-help}}\n\n{{all-args}}\n\n{}",
        placeholder.render(),
        placeholder.render_reset(),
        footer.ansi()
    );
    help::grouped_subcommands(command.styles(styles), HELP_GROUPS).help_template(template)
}

#[derive(Debug, Args)]
#[command(defer(configure))]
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
    #[arg(
        long,
        global = true,
        help_heading = "Cache options",
        help = help::inline(&rich!(
            "Include a header row in Raw TSV output; ignored by Console and `refresh`"
        ))
    )]
    headers: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Initialize a missing or empty cache directory (Console, Raw).
    #[command(after_help = init::after_help())]
    Init,
    /// Import content without calculating meta or ident (Console, Raw).
    Import(import::ImportArgs),
    /// List BLAKE3 IDs or selected cache columns (Console, Raw).
    List(list::ListArgs),
    /// Inspect cached content and named metadata (Console, Raw).
    Info(info::InfoArgs),
    /// Refresh meta or ident metadata (Console, Raw).
    Refresh(refresh::RefreshArgs),
    /// Verify cached content without reading metadata (Console, Raw).
    Verify(verify::VerifyArgs),
    /// Export one object's bytes to multiple destinations (Console, Raw).
    Export(export::ExportArgs),
    /// Remove selected or all cache-owned names; exported hard links remain (Console, Raw).
    Remove(remove::RemoveArgs),
    /// Rebuild the optional imohash lookup index (Console, Raw).
    #[command(after_help = rebuild_index::after_help())]
    RebuildIndex,
}

pub(crate) fn run(args: CacheArgs, ssh: SshArgs) -> Result<()> {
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
        headers: args.headers,
        target,
        ssh,
        executor: OnceCell::new(),
    };
    Runtime::new()?.block_on(async {
        match command {
            Command::Init => init::run(&context, &mut out).await?,
            Command::Import(args) => import::run(args, &context, &mut out).await?,
            Command::List(args) => list::run(args, &context, &mut out).await?,
            Command::Info(args) => info::run(args, &context, &mut out).await?,
            Command::Verify(args) => verify::run(args, &context, &mut out).await?,
            Command::Export(args) => export::run(args, &context, &mut out).await?,
            Command::Remove(args) => remove::run(args, &context, &mut out).await?,
            Command::RebuildIndex => rebuild_index::run(&context, &mut out).await?,
            Command::Refresh(args) => refresh::run(args, &context, &mut out).await?,
        }
        out.flush().map_err(Into::into)
    })
}

/// Resolve execution only after each leaf has validated its input; reuse one connection.
struct Context {
    cache: CacheInput,
    headers: bool,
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

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use clap::Args as _;

    use super::*;

    #[test]
    fn help_groups_cover_all_cache_subcommands() {
        let mut command = CacheArgs::augment_args(clap::Command::new("cache"));
        command.build();
        let actual: HashSet<&str> = command
            .get_subcommands()
            .map(clap::Command::get_name)
            .filter(|name| *name != "help")
            .collect();
        let mut grouped = HashSet::new();
        for (_, names) in HELP_GROUPS {
            for &name in *names {
                assert!(
                    grouped.insert(name),
                    "duplicate cache subcommand {name:?} in HELP_GROUPS"
                );
            }
        }
        assert_eq!(
            grouped, actual,
            "HELP_GROUPS must match all CacheArgs subcommands exactly"
        );
    }
}
