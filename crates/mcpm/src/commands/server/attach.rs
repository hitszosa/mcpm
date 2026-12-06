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
    let modifier = crate::display::server::attach::modifier_name();
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "
            - [Inline TUI](primary) (terminal default): keeps the inline input area below ordinary scrollback output; `{modifier}+Up/Down` adjusts its height.
            - [Console](primary) (`--no-ui`): ordinary console output without the inline interface.
            - [Raw](primary) (`--raw` or redirected stdout): disables TUI interaction, formatting, colors, progress, and hints.
            "
        ),
    );
    help.section(
        "Attachment",
        &rich!(
            "
            - Automatically attaches to an existing managed [Minecraft Server](primary) or [Velocity Node](primary) without starting a new one.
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
            - `@stop`: send graceful `stop` (Server) or `shutdown` (Velocity) without escalating to force-kill.
            - `@kill`: force-kill Java (or cancel a pending auto-restart).
            - `@speed`: toggle the speed row between compact `100ms` averages (default) and full `100ms`/`1000ms` lifetime peaks and averages; in Console/Raw mode, prints a snapshot. Local runs without traffic reporting show speed as unavailable.
            - `@debug <var_name> <true|false>`: toggle display debug variables (for example `display_content_range`).
            - `@@<command>`: send a built-in command name literally to the process.
            - `Ctrl+C`: sends graceful `stop` / `shutdown` (or cancels a pending auto-restart); another `Ctrl+C` while stopping force-kills Java.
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
            no_ui: args.attachment.no_ui,
            input_height,
        },
        ssh,
    )
}
