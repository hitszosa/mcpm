//! Auto-routed non-interactive console command execution CLI adapter delegating to `supports::managed::exec`.

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::{
            ServerFlagArgs,
            exec::{self as managed_exec, ExecRequest},
        },
    },
    help::{self, Help, SERVER_ONLY_TAG},
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let node = &crate::program::roots().node;
    let mut help = Help::new();
    help.section(
        "Workspace Routing",
        &rich!(
            "
            - Automatically targets either a [Minecraft Server](primary) or a [Velocity Node](primary) according to the host workspace manifest.
            - `-r`/`--require-rcon` [{SERVER_ONLY_TAG}](warning) is rejected on Velocity Node workspaces (Velocity always uses `stdin`).
            - Use `{node} exec --help` to see only Velocity-compatible options.
            "
        ),
    );
    help.section(
        "Behavior",
        &rich!(
            "
            - Requires the target to be Running and `Done` by default; pass `-f`/`--force` to send while starting, stopping, or waiting to restart (still fails if exited).
            - Sends literal console commands only (attach `@`-builtins are not interpreted); each command must be one line of at most `16 KiB`.
            - Pass `--` before commands containing negative coordinates or leading hyphens.
            - Pass `-r`/`--require-rcon` [{SERVER_ONLY_TAG}](warning) to fail instead of falling back to Java stdin.
            - Pass `--command-id` to deduplicate retries across invocations for the same run.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            `mcpm exec list`

            `mcpm exec -- tp Steve -10 64 -20`

            `printf 'save-all\\nlist\\n' | mcpm exec --stdin`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on TTY and when redirected): prints cleaned RCON output on stdout (uncolored when redirected); empty-output, stdin-delivery, and diagnostic notices go to stderr.
            - [JSON](primary) (`--json`): outputs a single JSON Object for one command or one flushed NDJSON line per command for `-i`/`--stdin` (`run_id`, `domain`, `command_id`, `command`, `status`, `channel`, `outcome`, `output`, `diagnostic`); `stderr` stays empty on success.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct ExecArgs {
    #[command(flatten)]
    target: ServerFlagArgs,
    #[arg(
        short = 'r',
        long,
        help = help::inline(&rich!(
            "Require RCON execution and refuse falling back to Java stdin [{SERVER_ONLY_TAG}](warning)"
        ))
    )]
    require_rcon: bool,
    /// Read one console command per non-empty line from stdin and execute serially.
    #[arg(short = 'i', long, conflicts_with_all = ["command", "command_id"])]
    stdin: bool,
    #[arg(
        short = 'f',
        long,
        help = help::inline(&rich!("Send even when the target is not yet `Done`"))
    )]
    force: bool,
    #[arg(
        long,
        value_name = "ID",
        conflicts_with = "stdin",
        help = help::inline(&rich!(
            "Explicit idempotency key for single-command execution (`1..=128` bytes)"
        ))
    )]
    command_id: Option<String>,
    #[arg(
        value_name = "COMMAND",
        trailing_var_arg = true,
        allow_hyphen_values = true,
        help = help::inline(&rich!(
            "Console command (single string or multiple words; use `--` before hyphenated arguments)"
        ))
    )]
    command: Vec<String>,
}

pub(super) fn run(args: ExecArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    managed_exec::run(
        ExecRequest {
            server: args.target.server,
            expected_domain: None,
            require_rcon: args.require_rcon,
            stdin: args.stdin,
            force: args.force,
            command_id: args.command_id,
            command: args.command,
        },
        ssh,
    )
}
