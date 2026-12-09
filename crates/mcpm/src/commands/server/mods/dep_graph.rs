//! Server-scoped dependency graph building and live/offline tree viewing.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, Subcommand, builder::StyledStr};
use kacco_rich::rich;

use super::graph_input::{ServerArgs, resolve_server_scope};
use crate::{
    commands::{
        execution::Runtime,
        supports::mods::{
            dep_graph::{
                build::{self, BuildOptions},
                view::{self, LiveViewBuildArgs, ViewQueryArgs},
            },
            reuse::QueryArgs,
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
    /// Build a server dependency graph and export JSON (Console, JSON).
    Build(BuildArgs),
    /// Show a server dependency tree live or inspect a saved graph JSON (Console, JSON).
    View(ViewArgs),
}

#[derive(Args, Debug)]
#[command(after_help = build_help())]
struct BuildArgs {
    #[command(flatten)]
    server: ServerArgs,
    #[command(flatten)]
    cache: QueryArgs,
    #[command(flatten)]
    options: BuildOptions,
}

#[derive(Args, Debug)]
#[command(after_help = view_help())]
struct ViewArgs {
    /// Read a locally saved dependency graph JSON instead of querying a server; pass - for stdin.
    #[arg(
        short = 'i',
        long = "from-file",
        visible_alias = "input",
        value_name = "FILE",
        conflicts_with_all = ["server", "no_cache", "include_disabled", "external", "parallelism"]
    )]
    from_file: Option<PathBuf>,
    #[command(flatten)]
    query: ViewQueryArgs,
    /// Registered server directory; defaults to the current directory in live mode.
    #[arg(short = 's', long = "server", value_name = "PATH", help_heading = "Live build options")]
    server: Option<PathBuf>,
    #[command(flatten, next_help_heading = "Live build options")]
    cache: QueryArgs,
    #[command(flatten)]
    build: LiveViewBuildArgs,
}

fn build_help() -> StyledStr {
    build::after_help(rich!(
        "Uses the registered server's loader, Minecraft version, and runtime components automatically. Supports remote servers via `--ssh` or a registered Remote workspace."
    ))
}

fn view_help() -> StyledStr {
    view::after_help(rich!(
        "In live mode, uses the registered server's loader and runtime components automatically, supporting `--ssh` and Remote workspaces. Offline mode (`-i` or piped graph JSON) runs locally and cannot be combined with `--ssh` or live options such as `-s` or `--no-cache`."
    ))
}

pub(super) fn run(args: DepGraphArgs, ssh: SshArgs) -> Result<()> {
    match args.command {
        DepGraphCommand::Build(args) => {
            let format = build::resolve_format()?;
            args.options.ensure_export_target(format)?;
            Runtime::new()?.block_on(async move {
                let (executor, scope) = args.server.resolve(args.cache.no_cache, ssh).await?;
                args.options.run(scope, &executor, format).await
            })
        }
        DepGraphCommand::View(args) => {
            let format = view::resolve_format()?;
            Runtime::new()?.block_on(async move {
                let has_explicit_live_args =
                    args.server.is_some() || args.cache.no_cache || args.build.has_explicit_args();
                let ssh_requested = ssh.is_requested();
                let server_path = args.server.unwrap_or_else(|| PathBuf::from("."));
                let no_cache = args.cache.no_cache;
                view::run(
                    args.from_file,
                    has_explicit_live_args,
                    ssh_requested,
                    args.build,
                    args.query,
                    format,
                    move || resolve_server_scope(server_path, no_cache, ssh),
                )
                .await
            })
        }
    }
}
