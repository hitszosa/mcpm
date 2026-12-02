//! Non-interactive Minecraft server command execution over the managed shim.

use std::{
    io::{self, BufRead},
    path::PathBuf,
};

use anyhow::{Context, Result, bail, ensure};
use clap::{Args, builder::StyledStr};
use mcpm_backend::operations::server::shim::{CommandVisibility, ServerStatus, State};

use super::{
    after_help::{Help, bold},
    shim_support,
};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    display::server::{exec as display, format_exit},
    ssh::SshArgs,
};

const MAX_COMMAND_BYTES: usize = 16 * 1024;

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.heading("Modes");
    help.line(&format!(
        "  {}: prints RCON output on stdout; empty/stdin notices go to stderr.",
        bold("Console")
    ));
    help.line(&format!(
        "  {}: prints raw RCON output on stdout with {} or redirected stdout; notices go to stderr.",
        bold("Raw"),
        bold("--raw")
    ));
    help.blank();
    help.heading("Behavior");
    help.line(&format!(
        "  Requires the server to be Running and Done by default; pass {} to override.",
        bold("-f/--force")
    ));
    help.line("  Sends literal Minecraft commands only (attach @-builtins are not interpreted).");
    help.line(&format!(
        "  Pass {} before commands containing negative coordinates or flags (e.g. {} tp Steve -10 64 -20).",
        bold("--"),
        bold("--")
    ));
    help.line(&format!(
        "  Pass {} to fail instead of falling back to Java stdin.",
        bold("-r/--require-rcon")
    ));
    help.line(&format!(
        "  Pass {} to deduplicate retries across invocations for the same run.",
        bold("--command-id")
    ));
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct ExecArgs {
    /// Registered server directory or Remote workspace; defaults to the current directory.
    #[arg(short = 's', long, value_name = "PATH", default_value = ".")]
    server: PathBuf,
    /// Require RCON execution and refuse falling back to Java stdin.
    #[arg(short = 'r', long)]
    require_rcon: bool,
    /// Read one Minecraft command per non-empty line from stdin and execute serially.
    #[arg(short = 'i', long, conflicts_with_all = ["command", "command_id"])]
    stdin: bool,
    /// Send even when the server is not yet Done.
    #[arg(short = 'f', long)]
    force: bool,
    /// Explicit idempotency key for single-command execution (1..=128 characters).
    #[arg(long, value_name = "ID", conflicts_with = "stdin")]
    command_id: Option<String>,
    /// Minecraft server command (single string or multiple words; use -- before hyphenated arguments).
    #[arg(value_name = "COMMAND", trailing_var_arg = true, allow_hyphen_values = true)]
    command: Vec<String>,
}

pub(super) fn run(args: ExecArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let commands = collect_commands(&args)?;
    let runtime = Runtime::new()?;
    runtime.block_on(run_async(args, commands, ssh))
}

async fn run_async(
    args: ExecArgs,
    commands: Vec<(String, String)>,
    ssh: SshArgs,
) -> Result<CommandOutcome> {
    let (executor, server, _) = shim_support::connect(ssh, args.server, "exec").await?;
    let snapshot = shim_support::inspect(&executor, server).await?;
    ensure_ready(&snapshot.state, args.force)?;

    // Explicit --command-id uses a stable dedicated listener UUID so cross-process retries hit
    // the shim's `(listener_id, command_id)` idempotency ledger.
    let listener_id = if args.command_id.is_some() {
        uuid::Uuid::nil().to_string()
    } else {
        uuid::Uuid::new_v4().to_string()
    };
    for (command_id, text) in commands {
        let result = shim_support::send_command_with_channel(
            &executor,
            &snapshot.reference,
            &listener_id,
            command_id,
            text,
            CommandVisibility::User,
            args.require_rcon,
        )
        .await?;
        display::write_result(&result)?;
    }
    Ok(CommandOutcome::Completed)
}

fn collect_commands(args: &ExecArgs) -> Result<Vec<(String, String)>> {
    if args.stdin {
        let stdin = io::stdin();
        let mut items = Vec::new();
        for (line_no, line) in stdin.lock().lines().enumerate() {
            let line = line.with_context(|| format!("failed to read stdin line {}", line_no + 1))?;
            let line = line.strip_suffix('\r').unwrap_or(&line);
            if line.trim().is_empty() {
                continue;
            }
            validate_command_line(line)?;
            items.push((uuid::Uuid::new_v4().to_string(), line.to_owned()));
        }
        ensure!(!items.is_empty(), "stdin contained no commands to execute");
        return Ok(items);
    }

    ensure!(
        !args.command.is_empty(),
        "provide a command to execute or pass -i/--stdin"
    );
    let joined = join_command(&args.command)?;
    let command_id = match &args.command_id {
        Some(id) => {
            ensure!(
                !id.is_empty() && id.len() <= 128,
                "--command-id must be between 1 and 128 bytes"
            );
            id.clone()
        }
        None => uuid::Uuid::new_v4().to_string(),
    };
    Ok(vec![(command_id, joined)])
}

fn join_command(parts: &[String]) -> Result<String> {
    let joined = if parts.len() == 1 {
        parts[0].clone()
    } else {
        parts.join(" ")
    };
    ensure!(
        !joined.trim().is_empty(),
        "command must not be empty or whitespace-only"
    );
    validate_command_line(&joined)?;
    Ok(joined)
}

fn validate_command_line(text: &str) -> Result<()> {
    ensure!(
        text.len() <= MAX_COMMAND_BYTES && !text.contains(['\0', '\n', '\r']),
        "command must be one line of at most 16 KiB"
    );
    Ok(())
}

fn ensure_ready(state: &State, force: bool) -> Result<()> {
    match state {
        State::Running {
            server_status: ServerStatus::Done,
            ..
        } => Ok(()),
        State::Exited { reason } => {
            bail!(
                "server is not running ({}); use `mcpm launch` to start it",
                format_exit(reason)
            );
        }
        State::Running { server_status, .. } => {
            if force {
                return Ok(());
            }
            let status = match server_status {
                ServerStatus::StartingOrUnknown => "Starting or unknown".to_owned(),
                ServerStatus::GeneratingChunks(pct) => format!("Generating chunks ({pct}%)"),
                ServerStatus::Stopping => "Stopping".to_owned(),
                ServerStatus::Exited => "Exited".to_owned(),
                ServerStatus::Done => unreachable!(),
            };
            bail!(
                "server is not Done yet ({status}); wait with `mcpm wait -u done` or pass -f/--force to send anyway"
            );
        }
        State::Stopping { .. } => {
            if force {
                return Ok(());
            }
            bail!("server is stopping; pass -f/--force to send anyway");
        }
        State::Killing => {
            if force {
                return Ok(());
            }
            bail!("server is being killed; pass -f/--force to send anyway");
        }
        State::Restarting { .. } => {
            if force {
                return Ok(());
            }
            bail!(
                "server is waiting to restart; wait with `mcpm wait -u done` or pass -f/--force"
            );
        }
    }
}
