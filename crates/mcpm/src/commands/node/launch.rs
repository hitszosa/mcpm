//! Velocity node launch CLI adapter delegating lifecycle execution to `supports::managed::launch`.

use std::time::Duration;

use anyhow::Result;
use clap::{Arg, ArgMatches, Args, FromArgMatches, ValueEnum};
use kacco::operations::shim::{AuthLaunchOptions, LaunchTarget, ShortcutOverride};
use kacco_lib::local::node::config::NodeOverrides;
use kacco_rich::rich;

use crate::{
    cli::mirror::MirrorArgs,
    commands::{
        CommandOutcome,
        supports::managed::{
            self, AttachmentArgs, OverrideArgs, TargetArgs,
            launch::{self as managed_launch, AuthArgs, LaunchRequest},
            shim_support::{self, WaitTarget},
        },
    },
    help::{self, Help},
    ssh::SshArgs,
};

fn after_help() -> clap::builder::StyledStr {
    let modifier = managed::modifier_name();
    let roots = crate::program::roots();
    let node = &roots.node;
    let server = &roots.server;
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "
            - [Inline TUI](primary) (terminal default without `-D`): keeps logs above, a framed dynamic status panel in the middle, and the inline input area at the bottom; `{modifier}+Up/Down` quick-switches between open cluster servers.
            - [Console](primary) (`--console` or redirected stdout without `-D`; default on TTY and when redirected with `-D`): ordinary console output without the inline interface (cleaned and uncolored when stdout is not a terminal), or a concise launch summary when `-D`/`--detach` is set.
            - [JSON](primary) (`--json`): foreground `launch` emits an NDJSON event stream (`launch_progress`, `launch_warning`, `cluster_issue`, `launch_starting`, `launched`, then live `attach` events); `-D`/`--detach` outputs a single JSON Object (`run_id`, `domain`, `server`, `route`, `initial_cursor`, `cursor`, `waited`, `channel`, `actual_channel`, `state`, `warnings`, `cluster_issues`); `stderr` stays empty on success.
            "
        ),
    );
    help.section(
        "Process",
        &rich!(
            "
            - Requires a registered [Velocity Node](primary) workspace (`node.toml`) and exposes only Velocity-compatible launch options (use `{server} launch` for auto-routing).
            - When `[cluster]` is configured in `node.toml`, orchestrates direct child servers recursively and synchronizes `velocity.toml` before starting Velocity; pass `--no-cluster` to skip cluster orchestration and launch only this node. Launching a child Velocity sub-node via `@route[/subroute...]` without `-D` opens the global cluster `attach` session pre-focused on that sub-node (use `{server} launch @<route>` to launch any child Server or Node).
            - Java runs as an independent background process, locally or on the selected SSH/Remote host, with console commands delivered over `stdin`; `launch` attaches by default (with TUI hints for built-in `@` commands and Velocity's fixed console commands `velocity`, `shutdown`, `glist`, `send`; leading `/` is flagged and stripped on `Tab`).
            - `-D`/`--detach`: return once Java starts and print its run ID; combine with `-w`/`--wait [done]` (and optional `--wait-timeout`) to wait until Velocity logs `Done` before returning.
            - Pressing `Ctrl+C` during startup preparation cancels before Java launches.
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
    help.section(
        "Examples",
        &rich!(
            "
            `{node} launch ./proxy`

            `{node} launch ./proxy -m 512M:1G -p 25577 -D -w done`
            "
        ),
    );
    help.finish()
}

#[derive(Debug)]
pub(super) struct LaunchArgs {
    options: LaunchOptions,
    shortcuts: Vec<ShortcutOverride>,
}

impl Args for LaunchArgs {
    fn augment_args(command: clap::Command) -> clap::Command {
        LaunchOptions::augment_args(command)
    }

    fn augment_args_for_update(command: clap::Command) -> clap::Command {
        LaunchOptions::augment_args_for_update(command)
    }
}

impl FromArgMatches for LaunchArgs {
    fn from_arg_matches(matches: &ArgMatches) -> std::result::Result<Self, clap::Error> {
        let options = LaunchOptions::from_arg_matches(matches)?;
        let shortcuts = managed_launch::extract_shortcuts(matches, &NodeOverrides::shortcuts());
        Ok(Self { options, shortcuts })
    }

    fn update_from_arg_matches(
        &mut self,
        matches: &ArgMatches,
    ) -> std::result::Result<(), clap::Error> {
        *self = Self::from_arg_matches(matches)?;
        Ok(())
    }
}

pub(super) fn configure_shortcuts(command: clap::Command, inherited: &[Arg]) -> clap::Command {
    let command = managed_launch::configure_mirror_args(command);
    managed::launch::register_shortcuts(command, inherited, NodeOverrides::shortcuts())
}

pub(super) fn run(args: LaunchArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let LaunchArgs { options, shortcuts } = args;
    let overrides = options.overrides.into_launch_overrides(shortcuts)?;
    let mirror_overrides = options.mirror.mirror_overrides()?;
    let auth = AuthLaunchOptions {
        auth_jar_policy: options.auth.auth_jar_policy.map(Into::into),
        mirror_overrides,
    };
    managed_launch::run(
        LaunchRequest {
            server: options.target.server,
            target: LaunchTarget::Node,
            overrides,
            auth,
            no_cluster: options.execution.no_cluster,
            detach: options.execution.detach,
            wait: options.execution.wait.map(Into::into),
            wait_timeout: options.execution.wait_timeout,
            input_height: options.attachment.resolved_input_height(),
        },
        ssh,
    )
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
struct LaunchOptions {
    #[command(flatten)]
    target: TargetArgs,
    #[command(flatten)]
    overrides: OverrideArgs,
    #[command(flatten)]
    execution: ExecutionArgs,
    #[command(flatten)]
    auth: AuthArgs,
    #[command(flatten)]
    mirror: MirrorArgs,
    #[command(flatten)]
    attachment: AttachmentArgs,
}

#[derive(Debug, Args)]
#[command(next_help_heading = "Execution options")]
struct ExecutionArgs {
    /// Skip [cluster] child orchestration and launch only this Velocity node.
    #[arg(long)]
    no_cluster: bool,
    /// Return once the managed Java process starts, without attaching.
    #[arg(short = 'D', long)]
    detach: bool,
    #[arg(
        short = 'w',
        long,
        requires = "detach",
        value_enum,
        value_name = "STATE",
        num_args = 0..=1,
        default_missing_value = "done",
        help = help::inline(&rich!(
            "Wait after detached launch until the node reaches `done`"
        ))
    )]
    wait: Option<NodeLaunchWaitTarget>,
    #[arg(
        long,
        requires = "wait",
        value_name = "DURATION",
        value_parser = shim_support::parse_duration,
        help = help::inline(&rich!(
            "Maximum duration to wait after detached launch (e.g. `30s`, `2m`, `500ms`)"
        ))
    )]
    wait_timeout: Option<Duration>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum NodeLaunchWaitTarget {
    Done,
}

impl From<NodeLaunchWaitTarget> for WaitTarget {
    fn from(value: NodeLaunchWaitTarget) -> Self {
        match value {
            NodeLaunchWaitTarget::Done => Self::Done,
        }
    }
}
