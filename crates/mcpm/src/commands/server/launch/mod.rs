//! Host-routed streaming launch with independent shim startup and optional attachment.

use crate::{
    cli::mirror::MirrorArgs,
    commands::CommandOutcome,
    help::{self, Help},
    ssh::SshArgs,
};
use anyhow::{Context, Result, ensure};
use clap::{Arg, ArgAction, ArgMatches, Args, FromArgMatches, ValueEnum};
use mcpm_backend::operations::server::shim;
use mcpm_lib::local::mc::server::authlib_injector::JarPolicy;
use mcpm_lib::local::mc::server::config::{ConfigurationOverrides, ConfigurationShortcut};
use mcpm_rich::rich;
use std::path::PathBuf;

/// Builds launch modes, process lifecycle, built-in commands, hints, and input rules.
fn after_help() -> clap::builder::StyledStr {
    let modifier = crate::display::server::attach::modifier_name();
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "
            - [Inline TUI](primary) (terminal default): keeps the inline input area below ordinary scrollback output; `{modifier}+Up/Down` adjusts its height. Timestamps and log bodies through `WARN` are muted; level markers are colored.
            - [Console](primary) (`--no-ui`): ordinary console output without the inline interface.
            - [Raw](primary) (`--raw` or redirected stdout): disables TUI interaction, formatting, colors, progress, and hints.
            "
        ),
    );
    help.section(
        "Process",
        &rich!(
            "
            - Java runs as an independent background process, locally or on the selected SSH/Remote host, with no automatic kill timeout.
            - `-D`/`--detach`: return once Java starts and print its run ID; combine with `-w`/`--wait [done|rcon]` to wait until `done` (default) or `rcon` before returning. Java keeps running.
            - `-c`/`--communication`: choose how commands reach this server run (`auto`, `rcon`, or `stdin`).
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
            - `@stop`: send `stop` without escalating to force-kill.
            - `@kill`: force-kill Java (or cancel a pending auto-restart).
            - `@speed`: toggle the speed row between compact `100ms` averages (default) and full `100ms`/`1000ms` lifetime peaks and averages; in Console/Raw mode, prints a snapshot. Local runs without traffic reporting show speed as unavailable.
            - `@debug <var_name> <true|false>`: toggle display debug variables (for example `display_content_range`).
            - `@@<command>`: send a built-in command name literally to the server.
            - `Ctrl+C`: sends `stop` (or cancels a pending auto-restart); another `Ctrl+C` while stopping force-kills Java.
            "
        ),
    );
    help.section(
        "Hints",
        &rich!(
            "
            - When connected over RCON in TUI mode, requests server `help` once for this attachment.
            - Hints appear for nonblank input, wrap long syntax, and show up to `5` candidates by default (`frontend/server.toml`).
            - Recognized `gamerule` syntax enables rule-name completion and flags invalid types or values without blocking submission.
            - Built-in hints remain available even if server help fails.
            "
        ),
    );
    help.section(
        "Command Input",
        &rich!(
            "
            - Empty input: `Up`/`Down` recalls commands submitted in this attachment until edited; `Down` past the newest entry clears input.
            - Non-empty input: `Up`/`Down` browses hints; `Tab` fills; `Enter` sends the current input even with syntax warnings.
            - Server commands and `@stop` are recommended only when the server is `Done`; otherwise press `Enter` twice within `3s` (configurable in `frontend/server.toml`) without other input to force send.
            - Commands are never trimmed; leading spaces display a warning in the Command Input title because Minecraft may not recognize them.
            "
        ),
    );
    help.finish()
}

#[derive(Debug)]
pub(super) struct LaunchArgs {
    options: LaunchOptions,
    shortcuts: Vec<(String, String)>,
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
struct LaunchOptions {
    #[command(flatten)]
    target: TargetArgs,
    #[command(flatten)]
    overrides: OverrideArgs,
    #[command(flatten)]
    auth: AuthArgs,
    #[command(flatten)]
    mirror: MirrorArgs,
    #[command(flatten)]
    execution: ExecutionArgs,
    #[command(flatten)]
    attachment: AttachmentArgs,
}

impl LaunchArgs {
    fn configuration_overrides(&self) -> Result<ConfigurationOverrides> {
        let mut overrides = self.options.overrides.build()?;
        for (path, value) in &self.shortcuts {
            overrides.set_shortcut(path, value)?;
        }
        Ok(overrides)
    }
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
        let shortcuts = matches
            .ids()
            .filter_map(|id| {
                let path = id.as_str().strip_prefix(SHORTCUT_ID_PREFIX)?;
                let value = matches.get_one::<String>(id.as_str())?;
                Some((path.to_owned(), value.clone()))
            })
            .collect();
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

const SHORTCUT_ID_PREFIX: &str = "configuration:";

pub(super) fn configure_shortcuts(command: clap::Command, inherited: &[Arg]) -> clap::Command {
    register_shortcuts(command, inherited, ConfigurationOverrides::shortcuts())
}

fn register_shortcuts(
    mut command: clap::Command,
    inherited: &[Arg],
    shortcuts: Vec<ConfigurationShortcut>,
) -> clap::Command {
    use std::collections::{HashMap, HashSet};

    let mut long_counts = HashMap::new();
    let mut short_counts = HashMap::new();
    for shortcut in &shortcuts {
        if let Some(long) = shortcut.command {
            *long_counts.entry(long).or_insert(0usize) += 1;
        }
        if let Some(short) = shortcut.command_short {
            *short_counts.entry(short).or_insert(0usize) += 1;
        }
    }
    let mut occupied_long = HashSet::from(["help".to_owned()]);
    let mut occupied_short = HashSet::from(['h']);
    for arg in command.get_arguments().chain(inherited.iter()) {
        if let Some(long) = arg.get_long() {
            occupied_long.insert(long.to_owned());
        }
        for alias in arg.get_all_aliases().unwrap_or_default() {
            occupied_long.insert(alias.to_owned());
        }
        if let Some(short) = arg.get_short() {
            occupied_short.insert(short);
        }
        occupied_short.extend(arg.get_all_short_aliases().unwrap_or_default());
    }
    for shortcut in shortcuts {
        let long = shortcut
            .command
            .filter(|name| long_counts[name] == 1 && !occupied_long.contains(*name));
        let short = shortcut
            .command_short
            .filter(|name| short_counts[name] == 1 && !occupied_short.contains(name));
        if long.is_none() && short.is_none() {
            continue;
        }
        let mut arg = Arg::new(format!("{SHORTCUT_ID_PREFIX}{}", shortcut.path))
            .action(ArgAction::Set)
            .num_args(1)
            .help(shortcut.help)
            .help_heading("Override options")
            .value_name(if shortcut.list { "ARGUMENT" } else { "VALUE" })
            .allow_hyphen_values(shortcut.list);
        if let Some(long) = long {
            arg = arg.long(long);
        }
        if let Some(short) = short {
            arg = arg.short(short);
        }
        command = command.arg(arg);
    }
    command
}

/// The registered server directory that launch preparation targets.
#[derive(Debug, Args)]
struct TargetArgs {
    /// Registered server directory on the selected host.
    #[arg(short = 's', long, value_name = "PATH", default_value = ".")]
    server: PathBuf,
}

/// Generic conf overrides and the composite memory convenience option.
#[derive(Debug, Args)]
#[command(next_help_heading = "Override options")]
struct OverrideArgs {
    #[arg(
        short = 'O',
        long = "override",
        value_name = "KEY=VALUE",
        help = help::inline(&rich!(
            "Override a `conf.toml` field for this launch (lists: `=` or `+` appends; `:=` clears and sets)"
        ))
    )]
    overrides: Vec<String>,
    #[arg(
        short = 'm',
        long,
        value_name = "[INITIAL:]MAXIMUM",
        help = help::inline(&rich!(
            "Override maximum heap, optionally also initial heap (`INITIAL:MAXIMUM`)"
        ))
    )]
    memory: Option<String>,
}

impl OverrideArgs {
    fn build(&self) -> Result<ConfigurationOverrides> {
        let mut overrides = ConfigurationOverrides::default();
        for assignment in &self.overrides {
            overrides.parse(assignment)?;
        }
        if let Some(memory) = &self.memory {
            if let Some((initial, maximum)) = memory.split_once(':') {
                ensure!(
                    !initial.is_empty() && !maximum.is_empty() && !maximum.contains(':'),
                    "memory must be MAXIMUM or INITIAL:MAXIMUM"
                );
                overrides.set("jvm.heap.initial", initial)?;
                overrides.set("jvm.heap.maximum", maximum)?;
            } else {
                overrides.set("jvm.heap.maximum", memory)?;
            }
        }
        Ok(overrides)
    }
}

/// Managed authentication endpoint and JAR lifecycle.
#[derive(Debug, Args)]
#[command(next_help_heading = "Execution options")]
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

/// Launch transport and whether the command attaches after Java starts.
#[derive(Debug, Args)]
#[command(next_help_heading = "Execution options")]
struct ExecutionArgs {
    #[arg(
        short = 'c',
        long,
        value_enum,
        help = help::inline(&rich!(
            "Command transport for this server run (defaults to `backend/server.toml` on the target host)"
        ))
    )]
    communication: Option<Communication>,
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
            "Wait after detached launch until the server reaches the target state (default: `done`)"
        ))
    )]
    wait: Option<LaunchWaitTarget>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum LaunchWaitTarget {
    Done,
    Rcon,
}

impl From<LaunchWaitTarget> for super::shim_support::WaitTarget {
    fn from(value: LaunchWaitTarget) -> Self {
        match value {
            LaunchWaitTarget::Done => Self::Done,
            LaunchWaitTarget::Rcon => Self::Rcon,
        }
    }
}

/// Inline attachment presentation; ignored when --detach is used.
#[derive(Debug, Args)]
#[command(next_help_heading = "Mode options")]
struct AttachmentArgs {
    /// Disable the inline interface and use Console/Raw output.
    #[arg(long)]
    no_ui: bool,
    #[arg(
        long,
        value_parser = clap::value_parser!(u16).range(3..),
        help = help::inline(&rich!(
            "Initial inline input height (min `3`, default from `frontend/server.toml`: `4`); `{}+Up/Down` adjusts while attached",
            crate::display::server::attach::modifier_name()
        ))
    )]
    input_height: Option<u16>,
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

pub(super) fn run(args: LaunchArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let overrides = args.configuration_overrides()?;
    let args = args.options;
    let mirror_overrides = args.mirror.mirror_overrides()?;
    let runtime = crate::commands::execution::Runtime::new()?;
    runtime.block_on(async move {
        let (executor, server, _) = ssh.create_executor(Some(args.target.server)).await?;
        let mut events = executor
            .call::<shim::Launch>(shim::LaunchInput {
                server: server.context("launch requires a server path")?,
                overrides,
                auth_jar_policy: args.auth.auth_jar_policy.map(Into::into),
                communication: args.execution.communication.map(Into::into),
                mirror_overrides,
                launch_request_id: uuid::Uuid::new_v4().to_string(),
            })
            .await?;
        let mut progress = crate::display::server::launch::LaunchProgress::default();
        let mut starting = false;
        let mut launched = None;
        let mut interrupt = std::pin::pin!(tokio::signal::ctrl_c());
        loop {
            tokio::select! {
                biased;
                signal = &mut interrupt => {
                    signal?;
                    if starting {
                        interrupt.set(tokio::signal::ctrl_c());
                        continue;
                    }
                    return Ok(CommandOutcome::Exited(130));
                }
                event = events.next() => match event {
                    Some(Ok(shim::LaunchEvent::Progress { message, bytes })) => {
                        progress.host_event(&message, bytes);
                    }
                    Some(Ok(shim::LaunchEvent::Warning(warning))) => {
                        progress.warning(&warning);
                    }
                    Some(Ok(shim::LaunchEvent::Starting)) => {
                        starting = true;
                        progress.starting();
                    }
                    Some(Ok(shim::LaunchEvent::Launched(value))) => launched = Some(value),
                    Some(Err(error)) => return Err(error),
                    None => break,
                }
            }
        }
        drop(progress);
        let launched = launched.context("launch ended without a shim handle")?;
        if args.execution.detach {
            if let Some(wait_target) = args.execution.wait {
                match super::shim_support::wait_until(
                    &executor,
                    &launched.reference,
                    wait_target.into(),
                    None,
                )
                .await?
                {
                    super::shim_support::WaitOutcome::Reached(_) => {}
                    super::shim_support::WaitOutcome::Interrupted => {
                        return Ok(CommandOutcome::Exited(130));
                    }
                }
            }
            println!("{}", launched.reference.run_id);
            return Ok(CommandOutcome::Completed);
        }
        let input_height = args
            .attachment
            .input_height
            .unwrap_or(crate::config::get().server.attach.input_height);
        super::attach::flow(
            executor,
            launched.reference,
            Some(launched.initial_cursor),
            None,
            args.attachment.no_ui,
            input_height,
        )
        .await
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflicting_shortcut_names_are_suppressed_independently() {
        let field = |path: &str, command, command_short| ConfigurationShortcut {
            path: path.into(),
            command,
            command_short,
            help: "",
            list: false,
        };
        let argv = register_shortcuts(
            clap::Command::new("launch"),
            &[Arg::new("ancestor").long("parent").alias("world")],
            vec![
                field("server.port", Some("shared"), Some('p')),
                field("jvm.gc.parallelThreads", Some("shared"), Some('q')),
                field("java.executable", Some("java"), Some('x')),
                field("server.world", Some("world"), Some('x')),
            ],
        );
        let matched = argv
            .clone()
            .try_get_matches_from(["launch", "-p25565", "-q2", "--java", "java"])
            .unwrap();
        for (id, value) in [
            ("configuration:server.port", "25565"),
            ("configuration:jvm.gc.parallelThreads", "2"),
            ("configuration:java.executable", "java"),
        ] {
            assert_eq!(matched.get_one::<String>(id).unwrap(), value);
        }
        for option in ["--shared", "-x", "--world"] {
            let error = argv
                .clone()
                .try_get_matches_from(["launch", option, "1"])
                .unwrap_err();
            assert_eq!(error.kind(), clap::error::ErrorKind::UnknownArgument);
        }
    }
}
