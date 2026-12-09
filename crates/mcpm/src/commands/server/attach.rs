//! Server attach CLI adapter delegating live session flow to `supports::managed::attach`.

use anyhow::Result;
use clap::Args;
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::{
            AttachmentArgs, TargetArgs,
            attach::{self as managed_attach, AttachRequest},
        },
    },
    help::{self, Help},
    ssh::SshArgs,
};

/// Builds attachment behavior, built-in commands, hints, input rules, and mode notes.
fn after_help() -> clap::builder::StyledStr {
    let modifier = crate::commands::supports::managed::modifier_name();
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "
            - [Inline TUI](primary) (terminal default): keeps the inline input area below ordinary scrollback output (in Velocity Node cluster sessions, `{modifier}+Up/Down` quick-switches between open cluster servers).
            - [Console](primary) (`--console` or redirected stdout): ordinary console output without the inline interface (cleaned and uncolored when stdout is not a terminal).
            - [JSON](primary) (`--json`): emits an NDJSON event stream (`focus`, `history_meta`, `log`, `log_gap`, `state`, `restarting`, `restart_started`, `command`, `command_gap`, `status`, `notice`, `error`, `exit`, `detached`); `stderr` stays empty on success.
            "
        ),
    );
    help.section(
        "Attachment",
        &rich!(
            "
            - Automatically attaches to an existing managed [Minecraft Server](primary) or [Velocity Node](primary) without starting a new one.
            - Addressing a cluster child via `@route[/subroute...]` opens the global cluster `attach` session anchored at `Root` and pre-focused on that child.
            - In a Velocity cluster, if `Root` has exited while managed children are still open, `attach` connects to the first open child in `Root:` tree order; whenever the monitored server exits, focus falls back to `Root`, then the next open child, and exits once all servers have closed.
            - Replays retained log lines on connect (default: one terminal screen, or `24` lines when unavailable); `--history-lines` changes the limit and `0` disables replay.
            - Re-attaching does not replay past command results.
            - Every attached client can send commands and see live results; replies from another client are labeled `Executed by another Listener`.
            "
        ),
    );
    help.section(
        "Built-in Commands",
        &rich!(
            "
            - `@detach` / EOF / `Ctrl+D`: detach without stopping Java.
            - `@status [target]`: show status of the current focus (no argument), `root` / `/`, or a cluster subserver (target argument in Velocity Node sessions only).
            - `@launch <target>`: start `root` / `/` or a cluster subserver asynchronously (Velocity Node sessions only).
            - `@stop [target]`: send graceful `stop` / `shutdown` to the current focus (no argument), `root` / `/`, or a cluster subserver without escalating to force-kill.
            - `@kill [target]`: force-kill the current focus (no argument), `root` / `/`, or a cluster subserver (or cancel a pending auto-restart).
            - `@switch <target>`: switch monitored focus to `root` / `/` or an open cluster subserver (Velocity Node sessions only).
            - `@speed`: toggle the speed row between compact `100ms` averages (default) and full `100ms`/`1000ms` lifetime peaks and averages; in Console mode, prints a snapshot. Local runs without traffic reporting show speed as unavailable.
            - `@debug <var_name> <true|false>`: toggle display debug variables (for example `display_content_range`).
            - `@@<command>`: send a built-in command name literally to the process.
            - `Ctrl+C`: sends graceful `stop` / `shutdown` to the currently monitored server (or cancels its pending auto-restart); another `Ctrl+C` while stopping force-kills it.
            "
        ),
    );
    help.section(
        "Hints",
        &rich!(
            "
            - Minecraft Server: requests server `help` once when connected over RCON in TUI mode; recognized `gamerule` syntax enables rule-name completion and advisory checks.
            - Velocity Node: provides fixed built-in console command hints (`velocity`, `shutdown`, `glist`, `send`); leading `/` is flagged and stripped on `Tab`.
            - Hints appear for nonblank input, wrap long syntax, and show up to `5` candidates by default (`frontend/server.toml`); built-in `@` hints remain available even if server help fails.
            "
        ),
    );
    help.section(
        "Command Input",
        &rich!(
            "
            - Empty input: `Up`/`Down` recalls commands submitted in this attachment until edited; `Down` past the newest entry clears input.
            - Non-empty input: `Up`/`Down` browses hints; `Tab` fills; `Enter` sends the current input even with syntax warnings.
            - Console commands and `@stop` are recommended only when the target is `Done`; otherwise press `Enter` twice within `3s` (configurable in `frontend/server.toml`) without other input to force send.
            - Commands are never trimmed; leading spaces display a warning in the input title.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct AttachArgs {
    #[command(flatten)]
    target: TargetArgs,
    #[arg(
        short = 'n',
        long,
        value_name = "LINES",
        help = help::inline(&rich!(
            "Number of retained log lines to replay (default: terminal height, or `24` when unavailable; `0` disables)"
        ))
    )]
    history_lines: Option<usize>,
    #[command(flatten)]
    attachment: AttachmentArgs,
}

pub(super) fn run(args: AttachArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let input_height = args.attachment.resolved_input_height();
    managed_attach::run(
        AttachRequest {
            server: args.target.server,
            expected_domain: None,
            history_lines: args.history_lines,
            input_height,
        },
        ssh,
    )
}
