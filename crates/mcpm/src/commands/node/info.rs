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
    output::{self, OUTPUT_OPTIONS_HEADING},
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
        &rich!(
            "
            - [Console](primary) (default on terminals and redirected output): styled Velocity node metadata, `velocity.toml` summary, and optional `[cluster]` configuration on TTY, or plain untruncated key-value output when redirected.
            - [JSON](primary) (`--json`): outputs a single JSON Object (`domain: \"node\"` with metadata, `identity`, `configuration`, `velocity_toml`, `cluster`, `start`, and `remote`); `stderr` stays empty on success.
            "
        ),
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
        help_heading = OUTPUT_OPTIONS_HEADING,
        help = help::inline(&rich!(
            "Show the complete startup command generated from `node.toml`"
        ))
    )]
    full_command: bool,
}

pub(super) fn run(args: InfoArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = output::resolve("node info", output::node::info::MODE)?;
    let runtime = Runtime::new()?;
    let (info, remote) = runtime.block_on(async {
        let resolved = ssh.connect_workspace(args.path).await?;
        let info = resolved
            .executor
            .call::<Info>(InfoInput {
                path: resolved.path,
                full_command: args.full_command,
            })
            .await?;
        Ok::<_, anyhow::Error>((info, resolved.remote))
    })?;
    let out = output::node::info::Output {
        node: &info,
        full_command: args.full_command,
        remote: remote.as_ref(),
    };
    let mut stdout = io::stdout().lock();
    output::render_console_json(&mut stdout, &out, format)
        .context("failed to write node information")?;
    stdout.flush().context("failed to flush node information")?;
    Ok(CommandOutcome::Completed)
}
