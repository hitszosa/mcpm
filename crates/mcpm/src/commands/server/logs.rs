//! Auto-routed read-only log inspection CLI adapter delegating to `supports::managed::logs`.

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::{
            TargetArgs,
            logs::{self as managed_logs, LogsOptions},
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
            - Read-only: automatically targets either a [Minecraft Server](primary) or a [Velocity Node](primary) and never sends commands.
            - Reads the managed log buffer (default `1 MiB` each for stdout and stderr in `backend/shim.toml`), including retained logs from the most recent exited run.
            - Defaults to the last `100` lines (`frontend/server.toml`) and exits; pass `-f`/`--follow` to stream live output until Java exits or `Ctrl+C` (exit code `130`).
            - `--lines 0` skips retained history (combine with `--follow` for live-only streaming, or with `--print-cursor` to read the current cursor).
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            `mcpm logs -n 50`

            `mcpm logs -f --source stderr`

            `mcpm logs --since-cursor 4096 --print-cursor`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on TTY and when redirected): cleaned Minecraft or Velocity log lines on stdout (colored on terminal, plain without ANSI when redirected, with Java stderr prefixed by `[[java stderr]]`); retention gaps and `--print-cursor` summaries go to stderr.
            - [JSON](primary) (`--json`): outputs a single JSON Object (`run_id`, `domain`, `server`, `source_filter`, `oldest_cursor`, `latest_cursor`, `cursor`, `gaps`, `entries`) for snapshot queries, or an NDJSON event stream (`log`, `gap`, trailing `end`) with `-f`/`--follow`; `stderr` stays empty on success.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct LogsArgs {
    #[command(flatten)]
    target: TargetArgs,
    #[command(flatten)]
    options: LogsOptions,
}

pub(super) fn run(args: LogsArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    managed_logs::run(args.options.into_request(args.target.server, None), ssh)
}
