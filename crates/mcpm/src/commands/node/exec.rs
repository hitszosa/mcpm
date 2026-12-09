//! Non-interactive Velocity console command execution CLI adapter delegating to `supports::managed::exec`.

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco::workspace::HostDomain;
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::{
            ServerFlagArgs,
            exec::{self as managed_exec, ExecRequest},
        },
    },
    help::{self, Help},
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let roots = crate::program::roots();
    let node = &roots.node;
    let server = &roots.server;
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Requires a registered [Velocity Node](primary) workspace and exposes only Velocity-compatible options (use `{server} exec` for auto-routing).
            - Requires the Velocity node to be Running and `Done` by default; pass `-f`/`--force` to send while starting, stopping, or waiting to restart (still fails if the node has exited).
            - Delivers literal Velocity console commands over `stdin` (attach `@`-builtins are not interpreted); each command must be one line of at most `16 KiB`.
            - Pass `--` before commands containing leading hyphens.
            - Pass `--command-id` to deduplicate retries across invocations for the same run.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            `{node} exec -s ./proxy velocity info`

            `{node} exec -s ./proxy -- velocity plugins`

            `printf 'velocity info\\nglist\\n' | {node} exec -s ./proxy --stdin`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on TTY and when redirected): stdin-delivery and diagnostic notices go to stderr; inspect output via `{node} logs`.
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
    /// Read one Velocity console command per non-empty line from stdin and execute serially.
    #[arg(short = 'i', long, conflicts_with_all = ["command", "command_id"])]
    stdin: bool,
    #[arg(
        short = 'f',
        long,
        help = help::inline(&rich!("Send even when the Velocity node is not yet `Done`"))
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
            "Velocity console command (single string or multiple words; use `--` before hyphenated arguments)"
        ))
    )]
    command: Vec<String>,
}

pub(super) fn run(args: ExecArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    managed_exec::run(
        ExecRequest {
            server: args.target.server,
            expected_domain: Some(HostDomain::Node),
            require_rcon: false,
            stdin: args.stdin,
            force: args.force,
            command_id: args.command_id,
            command: args.command,
        },
        ssh,
    )
}
