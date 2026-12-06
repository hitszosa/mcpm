//! Read-only Velocity node status restricted strictly to Node workspaces.

use std::io::{self, Write};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use kacco::workspace::HostDomain;
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        execution::Runtime,
        supports::managed::{TargetArgs, shim_support},
    },
    help::Help,
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Read-only: leaves the Velocity node unchanged without starting, stopping, restarting, or sending commands.
            - Requires the target directory to be a registered [Velocity Node](primary) workspace.
            - Any valid status exits `0`, including stopped, crashed, and no managed run; lookup or communication errors exit non-zero.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary): human-readable Velocity node state, process, proxy bind port verification, Java TCP listeners, and exit summary on terminal stdout.
            - [Raw](primary) (`--raw` or redirected stdout): 12 tab-separated columns; pass `-H`/`--headers` to include column names.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct StatusArgs {
    #[command(flatten)]
    target: TargetArgs,
    /// Include column names in Raw output; ignored in Console.
    #[arg(short = 'H', long)]
    headers: bool,
}

pub(super) fn run(args: StatusArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let runtime = Runtime::new()?;
    let (status, remote) = runtime.block_on(async {
        let (executor, server, remote) =
            shim_support::connect(ssh, args.target.server, "node status").await?;
        let status = shim_support::full_status(&executor, server, Some(HostDomain::Node)).await?;
        Ok::<_, anyhow::Error>((status, remote))
    })?;
    let mut stdout = io::stdout().lock();
    crate::display::node::status::write(&mut stdout, &status, remote.as_ref(), args.headers)
        .context("failed to write node status")?;
    stdout.flush().context("failed to flush node status")?;
    Ok(CommandOutcome::Completed)
}
