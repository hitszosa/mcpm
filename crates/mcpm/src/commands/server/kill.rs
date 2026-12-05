//! Force-kill a managed Java process or cancel a pending auto-restart without entering attach.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use mcpm_backend::operations::server::shim::{
    ExitReason, FullStatusOutput, KillResult, State,
};
use mcpm_rich::rich;

use super::shim_support::{self, WaitOutcome, WaitTarget};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    display::server::control as display,
    help::Help,
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Immediately force-kills Java or cancels a pending auto-restart.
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
    /// Registered server directory or Remote workspace; defaults to the current directory.
    #[arg(short = 's', long, value_name = "PATH", default_value = ".")]
    server: PathBuf,
    /// Return after dispatching kill without waiting for Java to exit.
    #[arg(short = 'W', long)]
    no_wait: bool,
}

pub(super) fn run(args: KillArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let runtime = Runtime::new()?;
    runtime.block_on(run_async(args, ssh))
}

async fn run_async(args: KillArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let (executor, server, _) = shim_support::connect(ssh, args.server, "kill").await?;
    let status = shim_support::full_status(&executor, server).await?;
    let FullStatusOutput::Managed(full) = status else {
        display::write_already_stopped("already_exited", None, None)?;
        return Ok(CommandOutcome::Completed);
    };
    let reference = full.snapshot.reference;
    if let State::Exited { reason } = &full.snapshot.state {
        display::write_already_stopped("already_exited", Some(&reference.run_id), Some(reason))?;
        return Ok(CommandOutcome::Completed);
    }

    let listener_id = uuid::Uuid::new_v4().to_string();
    let result = shim_support::send_kill(
        &executor,
        &reference,
        &listener_id,
        uuid::Uuid::new_v4().to_string(),
    )
    .await?;
    if result == KillResult::AlreadyExited {
        let final_snap = shim_support::inspect(&executor, reference.server.clone()).await?;
        if let Some(reason) = final_snap.state.exit_reason() {
            display::write_already_stopped(
                "already_exited",
                Some(&final_snap.reference.run_id),
                Some(reason),
            )?;
            return Ok(CommandOutcome::Completed);
        }
        // Still draining pipes / publishing finished.json; continue waiting unless --no-wait.
    }

    if args.no_wait {
        display::write_dispatched("kill_sent", "killing", "Kill sent", &reference.run_id)?;
        return Ok(CommandOutcome::Completed);
    }

    let final_snap = match shim_support::wait_until(&executor, &reference, WaitTarget::Exited, None).await? {
        WaitOutcome::Reached(snap) => *snap,
        WaitOutcome::Interrupted => return Ok(CommandOutcome::Exited(130)),
    };
    let reason = final_snap
        .state
        .exit_reason()
        .cloned()
        .unwrap_or(ExitReason::Exited);
    display::write_exited("killed", &reference.run_id, &reason)?;
    Ok(CommandOutcome::Completed)
}
