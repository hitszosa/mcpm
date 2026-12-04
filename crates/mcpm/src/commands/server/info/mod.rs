//! Server inspection and explicit metadata upgrades, with user decisions kept on the local console.

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::Args;
use mcpm_backend::operations::server::{
    info::{Info, InfoInput},
    upgrade::{
        ApplyUpgrade, ApplyUpgradeInput, PrepareUpgrade, PrepareUpgradeInput, UpgradeDecision,
    },
};
use mcpm_rich::rich;

use crate::{
    commands::execution::Runtime,
    help::{self, Help},
    ssh::SshArgs,
};

mod upgrade_prompt;

/// Builds metadata upgrade rules, target resolution, and output mode notes.
fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Legacy Upgrades",
        &rich!(
            "
            - Legacy registration (`v1`–`v4`) cannot be used by other server commands; run `info --upgrade` in Console mode first.
            - Without `--upgrade`, Console reports an upgrade error, still shows the legacy metadata, and exits non-zero.
            - Raw rejects legacy metadata without output, including with `--upgrade`.
            - Upgrading a detected Vanilla candidate or dropping an unsupported legacy loader requires local Console confirmation (default: `Cancel`).
            - Version `5` metadata is current and needs no upgrade.
            "
        ),
    );
    help.section(
        "Server Location",
        &rich!(
            "Explicit `--ssh` selects the remote host; otherwise workspace registration selects a local server or follows its saved connection."
        ),
    );
    help.section(
        "Modes",
        &rich!("Console (terminal stdout); Raw with `--raw` or redirected stdout (tab-separated server snapshot)."),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct InfoArgs {
    /// Server directory on the selected host; defaults to its current directory.
    #[arg(value_name = "PATH", default_value = ".")]
    path: PathBuf,
    #[arg(
        short = 'u',
        long,
        help = help::inline(&rich!(
            "Upgrade legacy registration (`v1`–`v4`); confirms Vanilla or unsupported loader changes in Console"
        ))
    )]
    upgrade: bool,
    #[arg(
        long,
        help = help::inline(&rich!(
            "Show the complete startup command generated from `launch.toml` and `conf.toml`"
        ))
    )]
    full_command: bool,
}

#[tracing::instrument(level = "debug", skip_all, err(level = "debug"))]
pub(super) fn run(args: InfoArgs, ssh: SshArgs) -> Result<crate::commands::CommandOutcome> {
    let runtime = Runtime::new()?;
    let result = runtime.block_on(async {
        let (executor, path, remote) = ssh.create_executor(Some(args.path)).await?;
        let path = path.context("server info requires a path")?;
        let info = if args.upgrade && crate::terminal::stdout_is_tty() {
            let preview = executor
                .call::<PrepareUpgrade>(PrepareUpgradeInput { path: path.clone() })
                .await?;
            if preview.from_version == preview.to_version {
                executor
                    .call::<Info>(InfoInput {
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
                        .call::<Info>(InfoInput {
                            path,
                            full_command: true,
                            allow_legacy: false,
                        })
                        .await?
                } else {
                    info
                }
            }
        } else {
            executor
                .call::<Info>(InfoInput {
                    path,
                    full_command: args.full_command,
                    allow_legacy: crate::terminal::stdout_is_tty(),
                })
                .await?
        };
        Ok(Some((info, remote)))
    })?;
    let Some((mut info, remote)) = result else {
        return Ok(crate::commands::CommandOutcome::Completed);
    };
    let upgrade_error = info.upgrade_required.take();
    let upgrade_required = upgrade_error.is_some();
    if let Some(report) = upgrade_error {
        crate::diagnostics::error(&report.into_error());
    }
    let mut stdout = io::stdout().lock();
    crate::display::server::write_snapshot(&mut stdout, &info, args.full_command, remote.as_ref())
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
