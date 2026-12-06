//! Read-only inspection restricted strictly to Velocity Node workspaces (`node.info`).

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::Args;
use kacco::operations::node::info::{Info, InfoInput};
use kacco_rich::rich;

use crate::{
    commands::{CommandOutcome, execution::Runtime},
    help::{self, Help},
    ssh::SshArgs,
};

fn after_help() -> clap::builder::StyledStr {
    let server = &crate::program::roots().server;
    let mut help = Help::new();
    help.section(
        "Inspection",
        &rich!(
            "
            - Requires the target directory to be a registered [Velocity Node](primary) workspace and exposes only Velocity-compatible options (use `{server} info` for auto-routing).
            - Reads `.mcpm/node.json`, `node.toml` presence, and a fault-tolerant read-only summary of `velocity.toml` (never exposes `forwarding.secret` contents).
            - Explicit `--ssh` selects the remote host; otherwise workspace registration selects a local node or follows its saved Remote connection.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!("Console (terminal stdout); Raw with `--raw` or redirected stdout (9 tab-separated columns)."),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct InfoArgs {
    /// Registered Velocity node directory on the selected host; defaults to the current directory.
    #[arg(value_name = "PATH", default_value = ".")]
    path: PathBuf,
    #[arg(
        long,
        help = help::inline(&rich!(
            "Show the complete startup command generated from `node.toml`"
        ))
    )]
    full_command: bool,
}

pub(super) fn run(args: InfoArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let runtime = Runtime::new()?;
    let (info, remote) = runtime.block_on(async {
        let (executor, path, remote) = ssh.create_executor(Some(args.path)).await?;
        let path = path.context("node info requires a directory path")?;
        let info = executor
            .call::<Info>(InfoInput {
                path,
                full_command: args.full_command,
            })
            .await?;
        Ok::<_, anyhow::Error>((info, remote))
    })?;
    let mut stdout = io::stdout().lock();
    crate::display::node::write_snapshot(&mut stdout, &info, args.full_command, remote.as_ref())
        .context("failed to write node information")?;
    stdout.flush().context("failed to flush node information")?;
    Ok(CommandOutcome::Completed)
}
