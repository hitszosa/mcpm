//! Creates a new Velocity proxy node in a missing or empty directory via `node.new`.

use std::{io, path::PathBuf};

use anyhow::{Context, Result, bail};
use clap::Args;
use kacco::operations::node::new::{New, NewEvent, NewInput, Prepared, PreparedSummary};
use kacco_rich::rich;

use crate::{
    cli::mirror::MirrorArgs,
    commands::{CommandOutcome, confirm, execution::Runtime},
    display::{
        console::ConsoleWriter,
        node::{NodeDownloadProgress, write_new_installed, write_new_preview},
        rich::block,
        style::OutputStyle,
    },
    help::{self, Help},
    ssh::SshArgs,
    terminal,
};

fn after_help() -> clap::builder::StyledStr {
    let node = &crate::program::roots().node;
    let mut help = Help::new();
    help.section(
        "Creation",
        &rich!(
            "
            - The parent directory must exist; the target must be missing or empty.
            - Downloads the SHA-256 verified Velocity proxy JAR as `velocity.jar` and writes `.mcpm/node.json`, `node.toml`, and `.mcpm/mcpm.json`.
            - Does not synthesize `velocity.toml` or `forwarding.secret`; Velocity generates them natively on first boot.
            - Console shows the resolved Velocity build and asks for confirmation unless `-y`/`--yes` is passed; Raw installs directly.
            "
        ),
    );
    help.section(
        "Version Selection",
        &rich!(
            "
            - `latest` (default): newest stable Velocity release and its highest-channel build.
            - `latest-snapshot`: newest Velocity snapshot build.
            - Exact version string (for example `4.3.1` or `3.5.1`), optionally paired with `-b`/`--build`.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            `{node} new ./proxy`

            `{node} new ./proxy -v latest-snapshot -y`

            `{node} new ./proxy -v 4.3.1 -b 45 --no-git`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!("Console (with confirmation unless `-y`); Raw with `--raw` or redirected stdout (9 tab-separated columns)."),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct NewArgs {
    /// New or empty node directory; defaults to the current directory.
    #[arg(value_name = "DIR_PATH", default_value = ".")]
    path: PathBuf,
    #[arg(
        short = 'v',
        long,
        value_name = "VERSION",
        default_value = "latest",
        help_heading = "Node options",
        help = help::inline(&rich!(
            "Exact Velocity version, `latest` stable release, or `latest-snapshot`"
        ))
    )]
    version: String,
    #[arg(
        short = 'b',
        long,
        value_name = "BUILD",
        help_heading = "Node options",
        help = help::inline(&rich!("Exact Velocity build number (or `latest`)"))
    )]
    build: Option<String>,
    /// Skip the interactive confirmation prompt in Console mode.
    #[arg(short = 'y', long, help_heading = "Node options")]
    yes: bool,
    #[command(flatten)]
    mirror: MirrorArgs,
    /// Skip Git discovery and initialization on the owning Host.
    #[arg(short = 'G', long, help_heading = "Git options")]
    no_git: bool,
    /// Ensure the node directory itself has a Git repository.
    #[arg(short = 'g', long, conflicts_with = "no_git", help_heading = "Git options")]
    git: bool,
    /// Show the complete generated startup command.
    #[arg(long, help_heading = "Result options")]
    full_command: bool,
}

pub(super) fn run(args: NewArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    Runtime::new()?.block_on(run_async(args, ssh))
}

async fn run_async(args: NewArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let mirror_overrides = args.mirror.mirror_overrides()?;
    let (executor, path, remote) = ssh.create_executor(Some(args.path)).await?;
    let path = path.context("node creation requires a directory path")?;

    let (prepared, summary) = prepare(
        &executor,
        NewInput::Prepare {
            path,
            version: Some(args.version),
            build: args.build,
            mirror_overrides,
        },
    )
    .await?;

    if terminal::stdout_is_tty() && !args.yes {
        write_new_preview(&mut io::stderr().lock(), &summary)
            .context("failed to write Velocity release preview")?;
        let proceed = confirm::prompt_default_yes_tty(
            &rich!("Download and create this Velocity node?"),
            "node creation confirmation",
        )?;
        if !proceed {
            let mut stderr = io::stderr().lock();
            let _ = block(
                &mut ConsoleWriter::new(&mut stderr),
                &rich!("[Node creation cancelled.](muted)"),
                &OutputStyle::stderr(),
            );
            return Ok(CommandOutcome::Completed);
        }
    }

    let mut stream = executor
        .call::<New>(NewInput::Install {
            prepared,
            no_git: args.no_git,
            git: args.git,
            full_command: args.full_command,
        })
        .await?;
    let mut progress = NodeDownloadProgress::new("Creating Velocity node...", "Creating node");
    let mut result = None;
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
                tokio::task::yield_now().await;
                drop(executor);
                bail!("Velocity node creation cancelled");
            }
            next = stream.next() => {
                let Some(event) = next else {
                    break;
                };
                match event? {
                    NewEvent::Progress { message, bytes } => match bytes {
                        Some((received, total)) => progress.bytes(&message, received, total),
                        None => progress.phase(&message),
                    },
                    NewEvent::Publishing { message } => {
                        publishing = true;
                        progress.phase(&message);
                    }
                    NewEvent::Installed(installed) => result = Some(*installed),
                    NewEvent::Prepared { .. } => {
                        bail!("node installation returned an unexpected preparation result")
                    }
                }
            }
        }
    }
    drop(progress);

    let installed = result.context("node creation stream ended without its result")?;
    write_new_installed(&installed, args.full_command, remote.as_ref())
        .context("failed to write created node information")?;
    Ok(CommandOutcome::Completed)
}

async fn prepare(
    executor: &kacco_exec::service::Executor,
    input: NewInput,
) -> Result<(Prepared, PreparedSummary)> {
    let mut progress =
        NodeDownloadProgress::new("Resolving Velocity build...", "Resolving Velocity version");
    let mut stream = executor.call::<New>(input).await?;
    let mut prepared = None;
    while let Some(event) = stream.next().await {
        match event? {
            NewEvent::Progress { message, .. } | NewEvent::Publishing { message } => {
                progress.phase(&message);
            }
            NewEvent::Prepared {
                prepared: value,
                summary,
            } => prepared = Some((*value, summary)),
            NewEvent::Installed(_) => {
                bail!("node preparation unexpectedly installed a Velocity node")
            }
        }
    }
    prepared.context("node preparation stream ended without a resolved build")
}
