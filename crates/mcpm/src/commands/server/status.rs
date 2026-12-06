//! Read-only managed workspace status auto-routing between Minecraft Server and Velocity Node.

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

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct StatusArgs {
    #[command(flatten)]
    target: TargetArgs,
    /// Include column names in Raw output; ignored in Console.
    #[arg(short = 'H', long)]
    headers: bool,
}

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Read-only: leaves the workspace unchanged without starting, stopping, restarting, or sending commands.
            - Automatically formats either a [Minecraft Server](primary) or [Velocity Node](primary) workspace according to its host domain.
            - Any valid status exits `0`, including stopped, crashed, and no managed run; lookup or communication errors exit non-zero.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary): human-readable state, process, ports, and domain details on terminal stdout.
            - [Raw](primary) (`--raw` or redirected stdout): tab-separated columns (14 for Server, 12 for Velocity Node); pass `-H`/`--headers` to include column names.
            "
        ),
    );
    help.finish()
}

pub(super) fn run(args: StatusArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let runtime = Runtime::new()?;
    let (status, remote) = runtime.block_on(async {
        let (executor, server, remote) =
            shim_support::connect(ssh, args.target.server, "status").await?;
        let status = shim_support::full_status(&executor, server, None).await?;
        Ok::<_, anyhow::Error>((status, remote))
    })?;
    let mut stdout = io::stdout().lock();
    match status.domain() {
        HostDomain::Server => crate::display::server::status::write(
            &mut stdout,
            &status,
            remote.as_ref(),
            args.headers,
        )
        .context("failed to write server status")?,
        HostDomain::Node => crate::display::node::status::write(
            &mut stdout,
            &status,
            remote.as_ref(),
            args.headers,
        )
        .context("failed to write node status")?,
    }
    stdout.flush().context("failed to flush status")?;
    Ok(CommandOutcome::Completed)
}
