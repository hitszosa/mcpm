//! Shared non-interactive command execution over the managed Host shim.

use std::{
    io::{self, BufRead, Write},
    path::PathBuf,
};

use anyhow::{Context, Result, bail, ensure};
use kacco::{
    operations::shim::{
        CommandOutcome as ShimCommandOutcome, CommandPayload, CommandResult, CommandStatus,
        CommandVisibility, NodeStage, RuntimeState, ServerStage, State,
    },
    workspace::HostDomain,
};

use super::shim_support;
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    output::{
        self, OutputFormat, ToConsole, ToJson,
        shared::{managed::exec as exec_output, workspace::format_exit},
    },
    ssh::SshArgs,
};

const MAX_COMMAND_BYTES: usize = 16 * 1024;

/// Parameters for non-interactive command execution against a managed instance.
#[derive(Debug)]
pub(crate) struct ExecRequest {
    pub(crate) server: PathBuf,
    pub(crate) expected_domain: Option<HostDomain>,
    pub(crate) require_rcon: bool,
    pub(crate) stdin: bool,
    pub(crate) force: bool,
    pub(crate) command_id: Option<String>,
    pub(crate) command: Vec<String>,
}

/// Validates and executes one or more commands against the target Host shim.
pub(crate) fn run(request: ExecRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = output::resolve("exec", exec_output::MODE)?;
    let commands = collect_commands(&request)?;
    let runtime = Runtime::new()?;
    runtime.block_on(run_async(request, commands, format, ssh))
}

async fn run_async(
    request: ExecRequest,
    commands: Vec<(String, String)>,
    format: OutputFormat,
    ssh: SshArgs,
) -> Result<CommandOutcome> {
    let (executor, server, _) = shim_support::connect(ssh, request.server).await?;
    let snapshot = shim_support::inspect(&executor, server, request.expected_domain).await?;
    let domain = snapshot.domain();
    if domain == HostDomain::Node && request.require_rcon {
        bail!("RCON is not supported for Velocity Node workspaces");
    }
    ensure_ready(&snapshot.state, domain, request.force)?;

    // Explicit --command-id uses a stable dedicated listener UUID so cross-process retries hit
    // the shim's `(listener_id, command_id)` idempotency ledger.
    let listener_id = if request.command_id.is_some() {
        uuid::Uuid::nil().to_string()
    } else {
        uuid::Uuid::new_v4().to_string()
    };
    for (command_id, text) in commands {
        let result = shim_support::send_command_with_channel(
            &executor,
            &snapshot.reference,
            Some(domain),
            &listener_id,
            command_id.clone(),
            CommandPayload::Literal(text.clone()),
            CommandVisibility::User,
            request.require_rcon,
        )
        .await?;
        ensure_succeeded(&result)?;
        let out = exec_output::Output {
            run_id: &snapshot.reference.run_id,
            domain,
            command_id: &command_id,
            command: &text,
            result: &result,
        };
        let mut stdout = io::stdout().lock();
        match format {
            OutputFormat::Console => out.to_console(&mut stdout, output::console_mode())?,
            OutputFormat::Json if request.stdin => {
                output::json::write_event(&mut stdout, &out.to_json())?;
            }
            OutputFormat::Json => {
                output::json::write_value(&mut stdout, &out)?;
                stdout.flush()?;
            }
            OutputFormat::Tsv | OutputFormat::Tui => {
                unreachable!("exec does not support {format:?}")
            }
        }
    }
    Ok(CommandOutcome::Completed)
}

fn ensure_succeeded(result: &CommandResult) -> Result<()> {
    if result.status != CommandStatus::Accepted {
        let detail = result
            .diagnostic
            .as_deref()
            .unwrap_or("Java has exited");
        bail!("{detail}");
    }
    if result.result == ShimCommandOutcome::Unknown {
        let detail = result
            .diagnostic
            .as_deref()
            .unwrap_or("command outcome is unknown; command was not replayed");
        bail!("{detail}");
    }
    Ok(())
}

fn collect_commands(request: &ExecRequest) -> Result<Vec<(String, String)>> {
    if request.stdin {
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
        !request.command.is_empty(),
        "provide a command to execute or pass -i/--stdin"
    );
    let joined = join_command(&request.command)?;
    let command_id = match &request.command_id {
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

fn ensure_ready(state: &State, domain: HostDomain, force: bool) -> Result<()> {
    let subject = domain.short_name();
    let launch_cmd = match domain {
        HostDomain::Server => crate::program::roots().server.command("launch"),
        HostDomain::Node => crate::program::roots().node.command("launch"),
    };
    let wait_cmd = match domain {
        HostDomain::Server => crate::program::roots().server.command("wait -u done"),
        HostDomain::Node => crate::program::roots().node.command("wait -u done"),
    };
    match state {
        State::Running { runtime } if runtime.is_done() => Ok(()),
        State::Exited { reason } => {
            bail!(
                "{subject} is not running ({}); use `{launch_cmd}` to start it",
                format_exit(reason)
            );
        }
        State::Running { runtime } => {
            if force {
                return Ok(());
            }
            let status = match runtime {
                RuntimeState::Server { stage, .. } => match stage {
                    ServerStage::StartingOrUnknown => "Starting or unknown".to_owned(),
                    ServerStage::GeneratingChunks(pct) => format!("Generating chunks ({pct}%)"),
                    ServerStage::Stopping => "Stopping".to_owned(),
                    ServerStage::Exited => "Exited".to_owned(),
                    ServerStage::Done => unreachable!(),
                },
                RuntimeState::Node { stage } => match stage {
                    NodeStage::Starting => "Starting".to_owned(),
                    NodeStage::Stopping => "Stopping".to_owned(),
                    NodeStage::Exited => "Exited".to_owned(),
                    NodeStage::Done => unreachable!(),
                },
            };
            bail!(
                "{subject} is not Done yet ({status}); wait with `{wait_cmd}` or pass -f/--force to send anyway"
            );
        }
        State::Stopping { .. } => {
            if force {
                return Ok(());
            }
            bail!("{subject} is stopping; pass -f/--force to send anyway");
        }
        State::Killing => {
            if force {
                return Ok(());
            }
            bail!("{subject} is being killed; pass -f/--force to send anyway");
        }
        State::Restarting { .. } => {
            if force {
                return Ok(());
            }
            bail!(
                "{subject} is waiting to restart; wait with `{wait_cmd}` or pass -f/--force"
            );
        }
    }
}
