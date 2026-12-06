//! Auto-routed force-kill CLI adapter delegating to `supports::managed::kill`.

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::{
            TargetArgs,
            kill::{self as managed_kill, KillRequest},
        },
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
            - Automatically targets either a [Minecraft Server](primary) or a [Velocity Node](primary); immediately force-kills Java or cancels a pending auto-restart.
            - Waits until Java has exited by default; pass `-W`/`--no-wait` to return immediately after dispatch.
            - Idempotent: exits `0` if Java has already exited or there is no managed run.
            - `Ctrl+C` cancels waiting with exit code `130`.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary): concise kill result on terminal stdout; idempotent notices on stderr.
            - [Raw](primary) (`--raw` or redirected stdout): tab-separated `action\\tstate\\trun_id\\tdetail`.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct KillArgs {
    #[command(flatten)]
    target: TargetArgs,
    /// Return after dispatching kill without waiting for Java to exit.
    #[arg(short = 'W', long)]
    no_wait: bool,
}

pub(super) fn run(args: KillArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    managed_kill::run(
        KillRequest {
            server: args.target.server,
            expected_domain: None,
            no_wait: args.no_wait,
        },
        ssh,
    )
}
