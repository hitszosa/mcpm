//! Daemon entry point: stdio operation serving, server shim hosting, and reusable per-user SSH links.

use anyhow::Result;
use clap::{Args, Parser, Subcommand};

mod config;
mod link;
mod logs;
mod serve;
mod shim;

/// Build identity owned by `kaccod` for CLI `-V` display and daemon-to-daemon handshake checks.
pub(crate) const BUILD_VERSION: &str = env!("MCPM_BUILD_VERSION");

#[derive(Parser)]
#[command(
    name = "kaccod",
    version = BUILD_VERSION,
    about = "Serve kacco operations or manage reusable SSH links"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Execute registered operations on stdin/stdout; stdout is reserved for protocol frames.
    Serve(ServeArgs),
    /// Own one Java process, receiving its immutable launch input through a private pipe.
    #[command(hide = true)]
    Shim,
    /// Start, inspect, or stop per-user SSH links.
    Link(LinkArgs),
}

#[derive(Args)]
pub(crate) struct ServeArgs {
    /// Application directory namespace (e.g. "mcpm"); defaults to "kacco".
    #[arg(long)]
    pub(crate) app_name: Option<String>,
    /// Optional caller-supplied default HTTP User-Agent when download.toml leaves it unset.
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) user_agent: Option<String>,
}

#[derive(Args)]
struct LinkArgs {
    #[command(subcommand)]
    command: Option<LinkCommand>,
    /// Use tab-separated output even in a terminal.
    #[arg(long, global = true)]
    raw: bool,
    /// SSH connection command for a foreground link.
    #[arg(value_name = "SSH")]
    ssh: Option<String>,
    /// Remote kaccod executable; otherwise use the remote daemon.path record, then PATH.
    #[arg(long)]
    daemon: Option<String>,
    /// Application directory namespace forwarded to remote `kaccod serve --app-name`.
    #[arg(long)]
    app_name: Option<String>,
    /// Default HTTP User-Agent forwarded to remote `kaccod serve --user-agent`.
    #[arg(long, allow_hyphen_values = true)]
    user_agent: Option<String>,
    /// Exit after this many seconds without clients or calls; zero disables idle exit.
    #[arg(long)]
    idle_timeout: Option<u64>,
    #[arg(long, hide = true)]
    link_config: Option<String>,
    #[arg(long, hide = true)]
    connection: Option<String>,
    #[arg(long, hide = true)]
    ready: bool,
}

#[derive(Subcommand)]
enum LinkCommand {
    /// Query live links and remove stale state records (Console and Raw TSV).
    List,
    /// Stop accepting work and drain calls; --force aborts immediately.
    Stop {
        ssh: Option<String>,
        #[arg(long, conflicts_with = "ssh")]
        all: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        daemon: Option<String>,
        #[arg(long)]
        app_name: Option<String>,
    },
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    let result: Result<()> = async {
        match cli.command {
            Command::Serve(args) => serve::run(args).await,
            Command::Shim => shim::run().await,
            Command::Link(args) => link::run(args).await,
        }
    }
    .await;
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            let mut causes = error.chain();
            if let Some(error) = causes.next() {
                eprintln!("error: {error}");
            }
            for cause in causes {
                eprintln!("  caused by: {cause}");
            }
            std::process::ExitCode::FAILURE
        }
    }
}
