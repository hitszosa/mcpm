//! Installs a mod loader onto an existing registered Vanilla server via `server.loader.add`.
//!
//! Keeps all version resolution, installer execution, verification, and publication on the
//! selected Host while rendering streaming progress, live 4-line installer activity, notices,
//! and Console/JSON server snapshots on the local terminal.

use std::{
    io::{self, Write},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result};
use clap::Args;
use kacco::operations::server::loader::{AddLoader, AddLoaderEvent, AddLoaderInput, AddLoaderStage};
use kacco_rich::rich;

use super::loader_spec::InstallerSpec;
use crate::{
    cli::mirror::MirrorArgs,
    commands::{CommandOutcome, execution::Runtime},
    help::{self, Help},
    output::{
        self, OUTPUT_OPTIONS_HEADING, OutputFormat, server::shared::loader::LoaderProgress,
    },
    ssh::SshArgs,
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
        "Mirrors",
        &rich!(
            "
            - Metadata, installer JAR, and installer internal downloads follow `--mirrors` in order.
            - Internal installer files automatically fall back to the next configured mirror on failure.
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
            "
            - [Console](primary) (default on terminals and redirected output): styled converted server snapshot on TTY or plain untruncated key-value output when redirected.
            - [JSON](primary) (`--json`): outputs a single JSON Object (`server`, `notices`, `remote`); `stderr` stays empty on success.
            "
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
    #[arg(long, help_heading = OUTPUT_OPTIONS_HEADING)]
    full_command: bool,
    #[command(flatten)]
    mirror: MirrorArgs,
}

pub(super) fn run(args: AddLoaderArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = output::resolve("add-loader", output::server::add_loader::MODE)?;
    let runtime = Runtime::new()?;
    let result = runtime.block_on(run_async(args, format, ssh));
    // Give local blocking cancellation cleanup time to terminate the installer process tree
    // and remove `.mcpm/loader-install/<id>/` before the process exits.
    runtime.shutdown_timeout(Duration::from_secs(5));
    result
}

async fn run_async(
    args: AddLoaderArgs,
    format: OutputFormat,
    ssh: SshArgs,
) -> Result<CommandOutcome> {
    let request = args.loader.into_request(args.loader_version)?;
    let mirror_overrides = args.mirror.mirror_overrides()?;
    let resolved = ssh.connect_workspace(args.server).await?;
    let executor = resolved.executor;
    let path = resolved.path;
    let remote = resolved.remote;
    let family = request.family;

    let mut stream = executor
        .call::<AddLoader>(AddLoaderInput {
            path,
            family,
            loader_version: request.version,
            mirror_overrides,
            force: args.force,
        })
        .await?;

    let mut progress =
        LoaderProgress::new(&format!("Preparing {family} installation..."), "Adding loader");
    let mut completed = None;
    let mut notices = Vec::new();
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
                return Err(output::InterruptedError("loader installation cancelled").into());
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
                        notices.push(notice);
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
    let out = output::server::add_loader::Output {
        server: &server,
        full_command: args.full_command,
        notices: &notices,
        remote: remote.as_ref(),
    };
    let mut stdout = io::stdout().lock();
    output::render_console_json(&mut stdout, &out, format)
        .context("failed to write converted server information")?;
    stdout
        .flush()
        .context("failed to flush converted server information")?;
    Ok(CommandOutcome::Completed)
}
