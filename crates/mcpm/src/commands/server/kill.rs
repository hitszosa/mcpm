//! Force-kill a managed Java process or cancel a pending auto-restart without entering attach.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use mcpm_backend::operations::server::shim::{
    ExitReason, FullStatusOutput, KillResult, State,
};

use super::{
    after_help::{Help, bold},
    shim_support::{self, WaitOutcome, WaitTarget},
};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    display::server::control as display,
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.heading("Modes");
    help.line(&format!(
        "  {}: concise kill result on terminal stdout; idempotent notices on stderr.",
        bold("Console")
    ));
    help.line(&format!(
        "  {}: tab-separated `action\\tstate\\trun_id\\tdetail` with {} or redirected stdout.",
        bold("Raw"),
        bold("--raw")
    ));
    help.blank();
    help.heading("Behavior");
    help.line("  Immediately terminates Java or cancels a pending auto-restart.");
    help.line(&format!(
        "  Waits until the final exit receipt is published by default; pass {} to return immediately.",
        bold("-W/--no-wait")
    ));
    help.line("  Idempotent: exits 0 if Java has already exited or there is no managed run.");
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
