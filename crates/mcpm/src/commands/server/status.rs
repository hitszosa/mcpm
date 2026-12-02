//! Read-only server status through the same local and SSH execution path.

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use mcpm_backend::operations::server::shim::{FullStatus, FullStatusInput};

use super::after_help::{Help, bold};
use crate::{commands::execution::Runtime, ssh::SshArgs};

#[derive(Args, Debug)]
#[command(after_help = help())]
pub(super) struct StatusArgs {
    /// Server directory on the selected host.
    #[arg(short = 's', long, value_name = "PATH", default_value = ".")]
    server: PathBuf,
    /// Include column names in Raw output; ignored in Console.
    #[arg(short = 'H', long)]
    headers: bool,
}

fn help() -> StyledStr {
    let mut help = Help::new();
    help.heading("Modes");
    help.line(&format!(
        "  {}: human-readable status when stdout is a terminal.",
        bold("Console")
    ));
    help.line(&format!(
        "  {}: tab-separated status with --raw or redirected stdout; --headers adds column names.",
        bold("Raw")
    ));
    help.blank();
    help.line("Read-only: does not start, stop, restart, or send commands to the server.");
    help.line("A valid status exits successfully, including stopped, crashed, and no managed run. Lookup or communication errors exit unsuccessfully.");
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
