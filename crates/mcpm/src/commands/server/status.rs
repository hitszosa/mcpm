//! Read-only server status through the same local and SSH execution path.

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use mcpm_backend::operations::server::shim::{FullStatus, FullStatusInput};
use mcpm_rich::rich;

use crate::{commands::execution::Runtime, help::Help, ssh::SshArgs};

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct StatusArgs {
    /// Server directory on the selected host.
    #[arg(short = 's', long, value_name = "PATH", default_value = ".")]
    server: PathBuf,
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
            - Read-only: leaves the server unchanged without starting, stopping, restarting, or sending commands.
            - Any valid status exits `0`, including stopped, crashed, and no managed run; lookup or communication errors exit non-zero.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary): human-readable server state, process, ports, RCON, and crash summary on terminal stdout.
            - [Raw](primary) (`--raw` or redirected stdout): 14 tab-separated columns; pass `-H`/`--headers` to include column names.
            "
        ),
    );
    help.finish()
}

pub(super) fn run(args: StatusArgs, ssh: SshArgs) -> Result<crate::commands::CommandOutcome> {
    let runtime = Runtime::new()?;
    let (status, remote) = runtime.block_on(async {
        let (executor, server, remote) = ssh.create_executor(Some(args.server)).await?;
        let server = server.context("server status requires a server directory")?;
        let status = executor
            .call::<FullStatus>(FullStatusInput { server })
            .await?;
        Ok::<_, anyhow::Error>((status, remote))
    })?;
    let mut stdout = io::stdout().lock();
    crate::display::server::status::write(&mut stdout, &status, remote.as_ref(), args.headers)
        .context("failed to write server status")?;
    stdout.flush().context("failed to flush server status")?;
    Ok(crate::commands::CommandOutcome::Completed)
}
