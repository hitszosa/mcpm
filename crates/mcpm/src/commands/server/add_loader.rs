//! Installs a mod loader onto an existing registered Vanilla server via `server.loader.add`.
//!
//! Keeps all version resolution, installer execution, verification, and publication on the
//! selected Host while rendering streaming progress, live 4-line installer activity, notices,
//! and Console/Raw server snapshots on the local terminal.

use std::{
    io::{self, Write},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use clap::Args;
use mcpm_backend::operations::server::{
    info::ServerInfo,
    loader::{AddLoader, AddLoaderEvent, AddLoaderInput, AddLoaderStage},
};
use mcpm_rich::rich;

use super::loader_spec::InstallerSpec;
use crate::{
    cli::source::SourceArgs,
    commands::execution::Runtime,
    display::{
        console::ConsoleWriter, rich::block, server::loader::LoaderProgress, style::OutputStyle,
    },
    help::{self, Help},
    server::RemoteInfo,
    ssh::SshArgs,
    terminal,
};

/// Builds eligibility, file-preservation, download source, and mode notes in reading order.
fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Eligibility",
        &rich!(
            "
            - Converts an existing registered [Vanilla](primary) server (`.mcpm/server.json`) in place to [forge](primary), [fabric](primary), or [neoforge](primary).
            - Modded, plugin-core, unrecognized, legacy (`v1`–`v4`), or currently running servers are rejected.
            - `launch.toml` must target the current host OS and use a `-jar` entry matching the registered Minecraft version.
            - Standalone plugin cores (`paper`, `purpur`, `folia`, `leaves`) cannot be added in place; create a new server with `new --loader <core>`.
            "
        ),
    );
    help.section(
        "Files",
        &rich!(
            "
            - Updates `.mcpm/server.json`, `launch.toml`, and required loader runtime files.
            - Preserves `conf.toml` byte-for-byte and never overwrites the original vanilla JAR.
            - Use `--force` to replace conflicting non-vanilla runtime files.
            "
        ),
    );
    help.section(
        "Sources",
        &rich!(
            "
            - Metadata, installer JAR, and installer internal downloads follow `--source` in order.
            - Internal installer files automatically fall back to the next configured source on failure.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            `mcpm add-loader fabric -s ./server`

            `mcpm add-loader neoforge:21.1.72 -s ./server`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "Console; Raw with `--raw` or redirected stdout (tab-separated server snapshot)."
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct AddLoaderArgs {
    #[arg(
        value_name = "LOADER[:VERSION]",
        help = help::inline(&rich!(
            "Target mod loader: [forge](primary), [fabric](primary), or [neoforge](primary), with optional `:<version>`"
        ))
    )]
    loader: InstallerSpec,
    /// Registered Vanilla server directory; defaults to the current directory.
    #[arg(short = 's', long, value_name = "PATH", default_value = ".")]
    server: PathBuf,
    #[arg(
        short = 'L',
        long,
        value_name = "VERSION",
        help = help::inline(&rich!(
            "Exact loader version to install; conflicts with inline `:<version>`"
        ))
    )]
    loader_version: Option<String>,
    /// Replace conflicting non-vanilla runtime files (never overwrites the original vanilla JAR).
    #[arg(short = 'f', long)]
    force: bool,
    /// Show the complete generated startup command.
    #[arg(long)]
    full_command: bool,
    #[command(flatten, next_help_heading = "Download options")]
    source: SourceArgs,
}

pub(super) fn run(args: AddLoaderArgs, ssh: SshArgs) -> Result<()> {
    let runtime = Runtime::new()?;
    let result = runtime.block_on(run_async(args, ssh));
    // Give local blocking cancellation cleanup time to terminate the installer process tree
    // and remove `.mcpm/loader-install/<id>/` before the process exits.
    runtime.shutdown_timeout(Duration::from_secs(5));
    result
}

async fn run_async(args: AddLoaderArgs, ssh: SshArgs) -> Result<()> {
    let request = args.loader.into_request(args.loader_version)?;
    let overrides = args.source.download_overrides()?;
    let (executor, path, remote) = ssh.create_executor(Some(args.server)).await?;
    let path = path.context("add-loader requires a server path")?;
    let family = request.family;

    let mut stream = executor
        .call::<AddLoader>(AddLoaderInput {
            path,
            family,
            loader_version: request.version,
            download_config: None,
            download_overrides: overrides,
            force: args.force,
        })
        .await?;

    let mut progress =
        LoaderProgress::new(&format!("Preparing {family} installation..."), "Adding loader");
    let mut completed = None;
    let mut publishing = false;
    let mut publishing_interrupt_notified = false;
    let mut ctrl_c = Box::pin(tokio::signal::ctrl_c());

    loop {
        tokio::select! {
            signal = &mut ctrl_c => {
                signal.context("failed to listen for Ctrl+C")?;
                if publishing {
                    if !publishing_interrupt_notified {
                        publishing_interrupt_notified = true;
                        progress.notice(
                            "Publication is already in progress; waiting for atomic commit to finish...",
                        );
                    }
                    ctrl_c.set(tokio::signal::ctrl_c());
                    continue;
                }
                drop(progress);
                drop(stream);
                // Let the local cancel watcher run or the remote session flush the abort frame.
                tokio::task::yield_now().await;
                drop(executor);
                bail!("loader installation cancelled");
            }
            next = stream.next() => {
                let Some(event) = next else {
                    break;
                };
                match event? {
                    AddLoaderEvent::Stage { stage, message } => {
                        if stage == AddLoaderStage::Publish {
                            publishing = true;
                        }
                        progress.phase(&message);
                    }
                    AddLoaderEvent::DownloadProgress {
                        message,
                        received,
                        total,
                    } => {
                        progress.bytes(&message, received, total);
                    }
                    AddLoaderEvent::InstallerStarted { .. } => {}
                    AddLoaderEvent::InstallerActivity(activity) => {
                        progress.activity(&activity);
                    }
                    AddLoaderEvent::Notice(notice) => {
                        progress.notice(&notice);
                    }
                    AddLoaderEvent::Completed(server) => {
                        completed = Some(*server);
                    }
                }
            }
        }
    }
    drop(progress);

    let server = completed.context("add-loader stream ended without its server snapshot")?;
    write_output(&server, args.full_command, remote.as_ref())
}

fn write_output(
    server: &ServerInfo,
    full_command: bool,
    remote: Option<&RemoteInfo>,
) -> Result<()> {
    let mut stdout = io::stdout().lock();
    crate::display::server::write_snapshot(&mut stdout, server, full_command, remote)
        .context("failed to write converted server information")?;
    if terminal::stdout_is_tty() {
        let mut output = ConsoleWriter::new(&mut stdout);
        writeln!(output)?;
        block(
            &mut output,
            &rich!("[Loader installed successfully.](success)"),
            &OutputStyle::new(),
        )?;
    }
    stdout
        .flush()
        .context("failed to flush converted server information")
}
