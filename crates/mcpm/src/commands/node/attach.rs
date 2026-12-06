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
            - Connects to an existing managed Velocity node without starting a new one.
            - Replays retained log lines on connect (default: one terminal screen, or `24` lines when unavailable); `-n`/`--history-lines` changes the limit and `0` disables replay.
            - Commands are delivered to Velocity over `stdin`; in TUI mode, hints cover both built-in `@` commands and Velocity's fixed console commands (`velocity`, `shutdown`, `glist`, `send`).
            "
        ),
    );
    help.section(
        "Built-in Commands",
        &rich!(
            "
            - `@detach` / EOF / `Ctrl+D`: detach without stopping Java.
            - `@stop`: send graceful `shutdown` without escalating to force-kill.
            - `@kill`: force-kill Java (or cancel a pending auto-restart).
            - `@speed`: toggle traffic rate display; `@debug <var> <true|false>`: toggle display debug variables.
            - `@@<command>`: send a built-in command name literally to Velocity.
            - `Ctrl+C`: sends graceful `shutdown` (or cancels a pending auto-restart); another `Ctrl+C` while stopping force-kills Java.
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
            no_ui: args.attachment.no_ui,
            input_height,
        },
        ssh,
    )
}
