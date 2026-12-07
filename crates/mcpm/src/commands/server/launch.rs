//! Host-routed streaming server launch frontend delegating lifecycle execution to `supports::managed`.

use std::time::Duration;

use anyhow::Result;
use clap::{Arg, ArgMatches, Args, FromArgMatches, ValueEnum};
use kacco::operations::shim::{self, ShortcutOverride};
use kacco_lib::local::{
    mc::server::{authlib_injector::JarPolicy, config::ConfigurationOverrides},
    node::config::NodeOverrides,
};
use kacco_rich::rich;

use crate::{
    cli::mirror::MirrorArgs,
    commands::{
        CommandOutcome,
        supports::managed::{
            self, AttachmentArgs, OverrideArgs, TargetArgs,
            launch::{self as managed_launch, AUTH_OPTIONS_HEADING, LaunchRequest},
            shim_support::{self, WaitTarget},
        },
    },
    help::{self, Help, NODE_ONLY_TAG, SERVER_ONLY_TAG},
    ssh::SshArgs,
};

/// Builds launch routing, modes, process lifecycle, built-in commands, hints, and input rules.
fn after_help() -> clap::builder::StyledStr {
    let modifier = crate::display::attach::modifier_name();
    let node = &crate::program::roots().node;
    let mut help = Help::new();
    help.section(
        "Workspace Routing",
        &rich!(
            "
            - Automatically launches either a [Minecraft Server](primary) or a [Velocity Node](primary) according to the target host's workspace manifest.
            - Options and groups marked [{SERVER_ONLY_TAG}](warning) are rejected on Velocity Node workspaces; options marked [{NODE_ONLY_TAG}](warning) are rejected on Minecraft Server workspaces.
            - Use `{node} launch --help` to see only Velocity-compatible launch options.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Inline TUI](primary) (terminal default): keeps the inline input area below ordinary scrollback output (Velocity Node workspaces also display a framed dynamic status panel between logs and input, and `{modifier}+Up/Down` quick-switches between open cluster servers). Timestamps and log bodies through `WARN` are muted; level markers are colored.
            - [Console](primary) (`--no-ui`): ordinary console output without the inline interface.
            - [Raw](primary) (`--raw` or redirected stdout): disables TUI interaction, formatting, colors, progress, and hints.
            "
        ),
    );
    help.section(
        "Process",
        &rich!(
            "
            - Java runs as an independent background process, locally or on the selected SSH/Remote host, with no automatic kill timeout; `launch` attaches to its console by default (launching a cluster child via `@route[/subroute...]` without `-D` opens the global cluster `attach` session pre-focused on that child).
            - `-D`/`--detach`: return once Java starts and print its run ID; combine with `-w`/`--wait [done|rcon]` to wait before returning (`rcon` is Minecraft Server only). Java keeps running.
            - Minecraft Server defaults to `backend/server.toml` communication policy (`auto`, `rcon`, or `stdin`); Velocity always uses `stdin`.
            - Pressing `Ctrl+C` during startup preparation cancels before Java launches.
            "
        ),
    );
    help.section(
        "Built-in Commands",
        &rich!(
            "
            - Every attached client can send commands and receive live results; replies from another client are labeled `Executed by another Listener`.
            - `@detach` / EOF / `Ctrl+D`: detach without stopping Java.
            - `@status [target]`: show status of the current focus (no argument), `root` / `/`, or a cluster subserver (target argument in Velocity Node sessions only).
            - `@launch <target>`: start `root` / `/` or a cluster subserver asynchronously (Velocity Node sessions only).
            - `@stop [target]`: send graceful `stop` / `shutdown` to the current focus (no argument), `root` / `/`, or a cluster subserver without escalating to force-kill.
            - `@kill [target]`: force-kill the current focus (no argument), `root` / `/`, or a cluster subserver (or cancel a pending auto-restart).
            - `@switch <target>`: switch monitored focus to `root` / `/` or an open cluster subserver (Velocity Node sessions only).
            - `@speed`: toggle the speed row between compact `100ms` averages (default) and full `100ms`/`1000ms` lifetime peaks and averages; in Console/Raw mode, prints a snapshot. Local runs without traffic reporting show speed as unavailable.
            - `@debug <var_name> <true|false>`: toggle display debug variables (for example `display_content_range`).
            - `@@<command>`: send a built-in command name literally to the active focus.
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
            - Hints appear for nonblank input, wrap long syntax, and show up to `5` candidates by default (`frontend/server.toml`); built-in `@` hints are always available in TUI mode.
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
        let shortcuts = managed_launch::extract_routed_shortcuts(matches);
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
    let command = command
        .mut_arg("mirrors", |arg| {
            arg.help_heading(AUTH_OPTIONS_HEADING).help(
                "Ordered mirrors/sources for authlib-injector downloads, comma-separated; replaces Host backend/download.toml when set",
            )
        })
        .mut_arg("timeout", |arg| arg.help_heading(AUTH_OPTIONS_HEADING));
    managed::launch::register_routed_shortcuts(
        command,
        inherited,
        ConfigurationOverrides::shortcuts(),
        NodeOverrides::shortcuts(),
    )
}

pub(super) fn run(args: LaunchArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let LaunchArgs { options, shortcuts } = args;
    let overrides = options.overrides.into_launch_overrides(shortcuts)?;
    let mirror_overrides = options.mirror.mirror_overrides()?;
    let wait = options.execution.wait.map(Into::into);
    let server_options = shim::ServerLaunchOptions {
        auth_jar_policy: options.auth.auth_jar_policy.map(Into::into),
        communication: options.execution.communication.map(Into::into),
        require_rcon_support: options.execution.detach && wait == Some(WaitTarget::Rcon),
        mirror_overrides,
    };
    managed_launch::run(
        LaunchRequest {
            server: options.target.server,
            target: shim::LaunchTarget::Auto { server_options },
            overrides,
            no_cluster: options.execution.no_cluster,
            detach: options.execution.detach,
            wait,
            wait_timeout: options.execution.wait_timeout,
            no_ui: options.attachment.no_ui,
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

/// Managed authentication JAR lifecycle options (Minecraft Server only).
#[derive(Debug, Args)]
#[command(next_help_heading = AUTH_OPTIONS_HEADING)]
struct AuthArgs {
    #[arg(
        long,
        value_enum,
        value_name = "POLICY",
        help = help::inline(&rich!(
            "Managed authentication JAR policy: `auto` repairs if needed, `local` forbids downloads, `refresh` reinstalls latest"
        ))
    )]
    auth_jar_policy: Option<AuthJarPolicy>,
}

/// Launch transport, detach, and wait controls.
#[derive(Debug, Args)]
#[command(next_help_heading = "Execution options")]
struct ExecutionArgs {
    #[arg(
        short = 'c',
        long,
        value_enum,
        help = help::inline(&rich!(
            "Command transport for this server run (defaults to `backend/server.toml` on the target host) [{SERVER_ONLY_TAG}](warning)"
        ))
    )]
    communication: Option<Communication>,
    #[arg(
        long,
        help = help::inline(&rich!(
            "Skip `[cluster]` child orchestration and launch only this Velocity node [{NODE_ONLY_TAG}](warning)"
        ))
    )]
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
            "Wait after detached launch until the target reaches `done` (default), or `rcon` [{SERVER_ONLY_TAG}](warning)"
        ))
    )]
    wait: Option<LaunchWaitTarget>,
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
enum LaunchWaitTarget {
    Done,
    Rcon,
}

impl From<LaunchWaitTarget> for WaitTarget {
    fn from(value: LaunchWaitTarget) -> Self {
        match value {
            LaunchWaitTarget::Done => Self::Done,
            LaunchWaitTarget::Rcon => Self::Rcon,
        }
    }
}

/// CLI spellings adapt to the backend policy; parsing never implements file lifecycle rules.
#[derive(Debug, Clone, Copy, ValueEnum)]
enum AuthJarPolicy {
    Auto,
    Local,
    Refresh,
}

impl From<AuthJarPolicy> for JarPolicy {
    fn from(value: AuthJarPolicy) -> Self {
        match value {
            AuthJarPolicy::Auto => Self::Auto,
            AuthJarPolicy::Local => Self::Local,
            AuthJarPolicy::Refresh => Self::Refresh,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Communication {
    Auto,
    Rcon,
    Stdin,
}

impl From<Communication> for shim::Communication {
    fn from(value: Communication) -> Self {
        match value {
            Communication::Auto => Self::Auto,
            Communication::Rcon => Self::Rcon,
            Communication::Stdin => Self::Stdin,
        }
    }
}
