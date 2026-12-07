//! Workspace inspection (`info`) with top-level auto-routing between Minecraft Server and
//! Velocity Node workspaces; legacy metadata upgrades remain strictly Minecraft Server-only.

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::Args;
use kacco::operations::{
    info::{Info as WorkspaceInfo, WorkspaceInfoInput, WorkspaceInfoOutput},
    server::{
        info::{Info as ServerInfoOp, InfoInput as ServerInfoInput},
        upgrade::{
            ApplyUpgrade, ApplyUpgradeInput, PrepareUpgrade, PrepareUpgradeInput, UpgradeDecision,
        },
    },
};
use kacco_rich::rich;

use crate::{
    commands::execution::Runtime,
    help::{self, Help, SERVER_ONLY_TAG},
    ssh::SshArgs,
};

mod upgrade_prompt;

/// Builds auto-routing behavior, legacy upgrade rules, target resolution, and output mode notes.
fn after_help() -> clap::builder::StyledStr {
    let node = &crate::program::roots().node;
    let mut help = Help::new();
    help.section(
        "Workspace Routing",
        &rich!(
            "
            - Automatically inspects either a [Minecraft Server](primary) or a [Velocity Node](primary) workspace according to the target host's workspace manifest.
            - `-u`/`--upgrade` [{SERVER_ONLY_TAG}](warning) is rejected on Velocity Node workspaces; use `{node} info --help` to see only Velocity options.
            - Explicit `--ssh` selects the remote host; otherwise workspace registration selects a local workspace or follows its saved Remote connection.
            "
        ),
    );
    help.section(
        "Legacy Upgrades (Server Only)",
        &rich!(
            "
            - Legacy Server registration (`v1`–`v4`) cannot be used by other commands; run `info --upgrade` in Console mode first.
            - Without `--upgrade`, Console reports an upgrade error, still shows the legacy metadata, and exits non-zero.
            - Raw rejects legacy metadata without output, including with `--upgrade`.
            - Upgrading a detected Vanilla candidate or dropping an unsupported legacy loader requires local Console confirmation (default: `Cancel`).
            "
        ),
    );
    help.section(
        "Modes",
        &rich!("Console (terminal stdout); Raw with `--raw` or redirected stdout (tab-separated workspace snapshot)."),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct InfoArgs {
    /// Server or node directory on the selected host; defaults to the current directory.
    #[arg(value_name = "PATH", default_value = ".")]
    path: PathBuf,
    #[arg(
        short = 'u',
        long,
        help = help::inline(&rich!(
            "Upgrade legacy Server registration (`v1`–`v4`); confirms Vanilla or unsupported loader changes in Console [{SERVER_ONLY_TAG}](warning)"
        ))
    )]
    upgrade: bool,
    #[arg(
        long,
        help = help::inline(&rich!(
            "Show the complete startup command generated from workspace configuration"
        ))
    )]
    full_command: bool,
}

#[tracing::instrument(level = "debug", skip_all, err(level = "debug"))]
pub(super) fn run(args: InfoArgs, ssh: SshArgs) -> Result<crate::commands::CommandOutcome> {
    let runtime = Runtime::new()?;
    let result = runtime.block_on(async {
        let resolved = ssh.connect_workspace(args.path).await?;
        let executor = resolved.executor;
        let path = resolved.path;
        let remote = resolved.remote;
        let output = if args.upgrade && crate::terminal::stdout_is_tty() {
            let preview = executor
                .call::<PrepareUpgrade>(PrepareUpgradeInput { path: path.clone() })
                .await?;
            let info = if preview.from_version == preview.to_version {
                executor
                    .call::<ServerInfoOp>(ServerInfoInput {
                        path,
                        full_command: args.full_command,
                        allow_legacy: false,
                    })
                    .await?
            } else {
                let decision = if let Some(candidate) = &preview.vanilla {
                    let Some(decision) = upgrade_prompt::choose(candidate)? else {
                        upgrade_prompt::cancelled()?;
                        return Ok::<_, anyhow::Error>(None);
                    };
                    decision
                } else if let Some(unsupported) = &preview.dropped_unsupported_loader {
                    if !upgrade_prompt::confirm_drop_unsupported_loader(unsupported)? {
                        upgrade_prompt::cancelled()?;
                        return Ok::<_, anyhow::Error>(None);
                    }
                    UpgradeDecision::Preserve
                } else {
                    UpgradeDecision::Preserve
                };
                let info = executor
                    .call::<ApplyUpgrade>(ApplyUpgradeInput {
                        path: path.clone(),
                        expected_revision: preview.revision,
                        decision,
                    })
                    .await?;
                upgrade_prompt::upgraded(preview.from_version, preview.to_version)?;
                if args.full_command {
                    executor
                        .call::<ServerInfoOp>(ServerInfoInput {
                            path,
                            full_command: true,
                            allow_legacy: false,
                        })
                        .await?
                } else {
                    info
                }
            };
            WorkspaceInfoOutput::Server(info)
        } else {
            executor
                .call::<WorkspaceInfo>(WorkspaceInfoInput {
                    path,
                    expected_domain: None,
                    full_command: args.full_command,
                    allow_legacy: crate::terminal::stdout_is_tty(),
                    upgrade_requested: args.upgrade,
                })
                .await?
        };
        Ok(Some((output, remote)))
    })?;
    let Some((output, remote)) = result else {
        return Ok(crate::commands::CommandOutcome::Completed);
    };
    match output {
        WorkspaceInfoOutput::Server(mut info) => {
            let upgrade_error = info.upgrade_required.take();
            let upgrade_required = upgrade_error.is_some();
            if let Some(report) = upgrade_error {
                crate::diagnostics::error(&report.into_error());
            }
            let mut stdout = io::stdout().lock();
            crate::display::server::write_snapshot(
                &mut stdout,
                &info,
                args.full_command,
                remote.as_ref(),
            )
            .context("failed to write server information")?;
            stdout
                .flush()
                .context("failed to flush server information")?;
            Ok(if upgrade_required {
                crate::commands::CommandOutcome::Exited(1)
            } else {
                crate::commands::CommandOutcome::Completed
            })
        }
        WorkspaceInfoOutput::Node(info) => {
            let mut stdout = io::stdout().lock();
            crate::display::node::write_snapshot(
                &mut stdout,
                &info,
                args.full_command,
                remote.as_ref(),
            )
            .context("failed to write node information")?;
            stdout
                .flush()
                .context("failed to flush node information")?;
            Ok(crate::commands::CommandOutcome::Completed)
        }
    }
}
