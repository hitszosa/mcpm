//! Velocity node attach CLI adapter delegating live session flow to `supports::managed::attach`.

use anyhow::Result;
use clap::Args;
use kacco::workspace::HostDomain;
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::{
            self, AttachmentArgs, TargetArgs,
            attach::{self as managed_attach, AttachRequest},
        },
    },
    help::{self, Help},
    ssh::SshArgs,
};

fn after_help() -> clap::builder::StyledStr {
    let modifier = managed::modifier_name();
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "
            - [Inline TUI](primary) (terminal default): keeps logs above, a framed dynamic status panel in the middle, and the inline input area at the bottom; `{modifier}+Up/Down` quick-switches between open cluster servers.
            - [Console](primary) (`--console` or redirected stdout): ordinary console output without the inline interface (cleaned and uncolored when stdout is not a terminal).
            - [JSON](primary) (`--json`): emits an NDJSON event stream (`focus`, `history_meta`, `log`, `log_gap`, `state`, `restarting`, `restart_started`, `command`, `command_gap`, `status`, `notice`, `error`, `exit`, `detached`); `stderr` stays empty on success.
            "
        ),
    );
    help.section(
        "Attachment",
        &rich!(
            "
            - Connects to an existing managed Velocity node or cluster without starting a new one; passing `@route[/subroute...]` opens the global cluster `attach` session anchored at `Root` and pre-focused on that child.
            - If `Root` has exited while managed children remain open, connects to the first open child in `Root:` tree order; whenever the monitored server exits, focus falls back to `Root`, then the next open child, and exits once all servers have closed.
            - Replays retained log lines on connect (default: one terminal screen, or `24` lines when unavailable); `-n`/`--history-lines` changes the limit and `0` disables replay.
            - In TUI mode, displays a framed dynamic status panel following the active focus above the input box, with `Root:` tree highlighting and live route completion for cluster `@` commands.
            "
        ),
    );
    help.section(
        "Built-in Commands",
        &rich!(
            "
            - `@detach` / EOF / `Ctrl+D`: detach without stopping Java.
            - `@status [target]`: show status of the current focus (no argument), `root` / `/`, or a cluster subserver.
            - `@launch <target>`: launch `root` / `/` or a cluster subserver asynchronously in the background.
            - `@stop [target]`: send graceful stop to the current focus (no argument), or asynchronously to `root` / `/` or a cluster subserver, without escalating to force-kill.
            - `@kill [target]`: force-kill the current focus (no argument), `root` / `/`, or a cluster subserver (or cancel a pending auto-restart).
            - `@switch <target>`: switch monitored focus to `root` / `/` or an open cluster subserver.
            - `@speed`: toggle traffic rate display; `@debug <var> <true|false>`: toggle display debug variables.
            - `@@<command>`: send a built-in command name literally to the active focus.
            - `Ctrl+C`: sends graceful stop to the active focus (or cancels its pending auto-restart); another `Ctrl+C` while stopping force-kills it.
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
            expected_domain: Some(HostDomain::Node),
            history_lines: args.history_lines,
            input_height,
        },
        ssh,
    )
}
