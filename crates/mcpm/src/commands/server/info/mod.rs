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
    output::{self, OUTPUT_OPTIONS_HEADING, OutputFormat},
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
            - JSON rejects legacy metadata without stdout output; combining `--upgrade` with JSON mode exits with code `2`.
            - Upgrading a detected Vanilla candidate or dropping an unsupported legacy loader requires local interactive Console confirmation (default: `Cancel`).
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on terminals and redirected output): styled Server or Velocity Node metadata on TTY, or plain untruncated key-value output when redirected.
            - [JSON](primary) (`--json`): outputs a single JSON Object (`domain: \"server\" | \"node\"`, matching `node info --json` on Velocity workspaces); `stderr` stays empty on success.
            "
        ),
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
            "Upgrade legacy Server registration (`v1`–`v4`); confirms Vanilla or unsupported loader changes in interactive Console [{SERVER_ONLY_TAG}](warning)"
        ))
    )]
    upgrade: bool,
    #[arg(
        long,
        help_heading = OUTPUT_OPTIONS_HEADING,
        help = help::inline(&rich!(
            "Show the complete startup command generated from workspace configuration"
        ))
    )]
    full_command: bool,
}

#[tracing::instrument(level = "debug", skip_all, err(level = "debug"))]
pub(super) fn run(args: InfoArgs, ssh: SshArgs) -> Result<crate::commands::CommandOutcome> {
    let format = output::resolve("info", output::server::info::MODE)?;
    if args.upgrade && format == OutputFormat::Json {
        return Err(output::UsageError::InvalidArgument(
            "--upgrade cannot be used with JSON output mode".into(),
        )
        .into());
    }
    let is_console = format == OutputFormat::Console;
    let runtime = Runtime::new()?;
    let result = runtime.block_on(async {
        let resolved = ssh.connect_workspace(args.path).await?;
        let executor = resolved.executor;
        let path = resolved.path;
        let remote = resolved.remote;
        let workspace = if args.upgrade && is_console {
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
                    allow_legacy: is_console,
                    upgrade_requested: args.upgrade,
                })
                .await?
        };
        Ok(Some((workspace, remote)))
    })?;
    let Some((mut workspace, remote)) = result else {
        return Ok(crate::commands::CommandOutcome::Completed);
    };
    let upgrade_required = match &mut workspace {
        WorkspaceInfoOutput::Server(info) => {
            if let Some(report) = info.upgrade_required.take() {
                crate::diagnostics::error(&report.into_error());
                true
            } else {
                false
            }
        }
        WorkspaceInfoOutput::Node(_) => false,
    };
    let out = output::server::info::Output {
        workspace: &workspace,
        full_command: args.full_command,
        remote: remote.as_ref(),
    };
    let mut stdout = io::stdout().lock();
    output::render_console_json(&mut stdout, &out, format)
        .context("failed to write workspace information")?;
    stdout
        .flush()
        .context("failed to flush workspace information")?;
    Ok(if upgrade_required {
        crate::commands::CommandOutcome::Exited(1)
    } else {
        crate::commands::CommandOutcome::Completed
    })
}
