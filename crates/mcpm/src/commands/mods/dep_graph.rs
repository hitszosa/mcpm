//! Standalone dependency graph building, live/offline tree viewing, and saved-graph statistics.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, Subcommand, builder::StyledStr};
use kacco::operations::mods::loading::ScopeInput;
use kacco_rich::rich;

use crate::{
    commands::{
        execution::Runtime,
        supports::mods::{
            dep_graph::{
                build::{self, BuildOptions},
                stats::{self, StatsArgs},
                view::{self, LiveViewBuildArgs, ViewQueryArgs},
            },
            loaders::LoaderArgs,
            reuse::CacheArgs,
            target,
        },
    },
    ssh::SshArgs,
};

#[derive(Args, Debug)]
pub(super) struct DepGraphArgs {
    #[command(subcommand)]
    command: DepGraphCommand,
}

#[derive(Subcommand, Debug)]
enum DepGraphCommand {
    /// Build a dependency graph from a mod directory and export JSON (Console, JSON).
    Build(BuildArgs),
    /// Show a mod directory dependency tree live or inspect a saved graph JSON (Console, JSON).
    View(ViewArgs),
    /// Summarize nodes, candidates, edges, and failures in a saved dependency graph JSON (Console, TSV, JSON).
    Stats(StatsArgs),
}

#[derive(Args, Debug)]
#[command(after_help = build_help())]
struct BuildArgs {
    /// Directory containing mod files; defaults to the current directory.
    #[arg(value_name = "DIR", default_value = ".")]
    directory: PathBuf,
    #[command(flatten)]
    loaders: LoaderArgs,
    #[command(flatten)]
    cache: CacheArgs,
    #[command(flatten)]
    options: BuildOptions,
}

#[derive(Args, Debug)]
#[command(after_help = view_help())]
struct ViewArgs {
    /// Read a locally saved dependency graph JSON instead of scanning a directory; pass - for stdin.
    #[arg(
        short = 'i',
        long = "from-file",
        visible_alias = "input",
        value_name = "FILE",
        conflicts_with_all = [
            "directory",
            "loader",
            "loaders",
            "no_cache",
            "cache_dir",
            "include_disabled",
            "external",
            "parallelism"
        ]
    )]
    from_file: Option<PathBuf>,
    #[command(flatten)]
    query: ViewQueryArgs,
    /// Directory containing mod files; defaults to the current directory in live mode.
    #[arg(short = 'd', long = "directory", value_name = "DIR", help_heading = "Live build options")]
    directory: Option<PathBuf>,
    #[command(flatten, next_help_heading = "Live build options")]
    loaders: LoaderArgs,
    #[command(flatten, next_help_heading = "Live build options")]
    cache: CacheArgs,
    #[command(flatten)]
    build: LiveViewBuildArgs,
}

fn build_help() -> StyledStr {
    build::after_help(rich!(
        "Scans enabled `.jar` files in the target directory (not recursive). Use `--loader` or `--loaders` to restrict loaders, and `--external` to supply runtime components. Supports remote directories via `--ssh`."
    ))
}

fn view_help() -> StyledStr {
    view::after_help(rich!(
        "In live mode, scans the target directory (default `.`) and supports `--loader`/`--loaders`, cache options, and `--ssh`. Offline mode (`-i` or piped graph JSON) runs locally and cannot be combined with `--ssh` or live options such as `-d`, `-l`, or `--no-cache`."
    ))
}

pub(super) fn run(args: DepGraphArgs, ssh: SshArgs) -> Result<()> {
    match args.command {
        DepGraphCommand::Build(args) => {
            let format = build::resolve_format()?;
            args.options.ensure_export_target(format)?;
            Runtime::new()?.block_on(async move {
                let mut scope = ScopeInput::Directory {
                    directory: args.directory,
                    loaders: args.loaders.ids(),
                    cache: args.cache.selection(),
                };
                let executor = target::executor(&mut scope, ssh).await?;
                args.options.run(scope, &executor, format).await
            })
        }
        DepGraphCommand::View(args) => {
            let format = view::resolve_format()?;
            Runtime::new()?.block_on(async move {
                let loaders = args.loaders.ids();
                let has_explicit_live_args = args.directory.is_some()
                    || !loaders.is_empty()
                    || args.cache.is_explicit()
                    || args.build.has_explicit_args();
                let ssh_requested = ssh.is_requested();
                let directory = args.directory.unwrap_or_else(|| PathBuf::from("."));
                let cache = args.cache.selection();
                view::run(
                    args.from_file,
                    has_explicit_live_args,
                    ssh_requested,
                    args.build,
                    args.query,
                    format,
                    move || async move {
                        let mut scope = ScopeInput::Directory {
                            directory,
                            loaders,
                            cache,
                        };
                        let executor = target::executor(&mut scope, ssh).await?;
                        Ok((executor, scope))
                    },
                )
                .await
            })
        }
        DepGraphCommand::Stats(args) => {
            let format = stats::resolve_format()?;
            Runtime::new()?.block_on(stats::run(args, ssh, format))
        }
    }
}
