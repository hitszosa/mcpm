//! Shared managed launch execution stream and dynamic configuration shortcut registration.

use std::{
    collections::{HashMap, HashSet},
    io::{self, Write},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result};
use clap::{Arg, ArgAction, ArgMatches, Args, ValueEnum, builder::StyledStr};
use kacco::operations::shim::{
    self, AuthLaunchOptions, LaunchOverrides, LaunchTarget, ShortcutOverride,
};
use kacco_lib::local::managed::{authlib_injector::JarPolicy, overrides::ConfigurationShortcut};
use kacco_rich::rich;

use super::{
    attach,
    shim_support::{self, WaitOutcome, WaitTarget},
};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    help,
    output::{
        self, OutputFormat, StableLabel, ToJson,
        shared::managed::{
            attach::{self as attach_output, json::AttachEvent},
            launch::{self as launch_output, LaunchProgress},
        },
    },
    ssh::SshArgs,
};

/// Arg ID prefix used by [`register_shortcuts`] and [`extract_shortcuts`].
pub(crate) const SHORTCUT_ID_PREFIX: &str = "configuration:";

/// Help heading for domain-neutral launch override options.
pub(crate) const OVERRIDE_OPTIONS_HEADING: &str = "Override options";

/// Help heading for authentication and managed `authlib-injector` download options.
pub(crate) const AUTH_OPTIONS_HEADING: &str = "Auth options";

/// Managed authentication JAR lifecycle options shared by Minecraft Server and Velocity Node launch.
#[derive(Debug, Args)]
#[command(next_help_heading = AUTH_OPTIONS_HEADING)]
pub(crate) struct AuthArgs {
    #[arg(
        long,
        value_enum,
        value_name = "POLICY",
        help = help::inline(&rich!(
            "Managed authentication JAR policy: `auto` repairs if needed, `local` forbids downloads, `refresh` reinstalls latest"
        ))
    )]
    pub(crate) auth_jar_policy: Option<AuthJarPolicy>,
}

/// CLI spellings adapt to the backend policy; parsing never implements file lifecycle rules.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum AuthJarPolicy {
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

/// Places flattened `MirrorArgs` options under [`AUTH_OPTIONS_HEADING`] with launch-specific help.
pub(crate) fn configure_mirror_args(command: clap::Command) -> clap::Command {
    command
        .mut_arg("mirrors", |arg| {
            arg.help_heading(AUTH_OPTIONS_HEADING).help(
                "Ordered mirrors/sources for authlib-injector downloads, comma-separated; replaces Host backend/download.toml when set",
            )
        })
        .mut_arg("timeout", |arg| arg.help_heading(AUTH_OPTIONS_HEADING))
}

/// Parameters for starting a managed Java instance through the Host shim.
pub(crate) struct LaunchRequest {
    pub(crate) server: PathBuf,
    pub(crate) target: LaunchTarget,
    pub(crate) overrides: LaunchOverrides,
    pub(crate) auth: AuthLaunchOptions,
    pub(crate) no_cluster: bool,
    pub(crate) detach: bool,
    pub(crate) wait: Option<WaitTarget>,
    pub(crate) wait_timeout: Option<Duration>,
    pub(crate) input_height: u16,
}

/// Runs Host-routed streaming launch, optional detached wait, or interactive attachment.
pub(crate) fn run(request: LaunchRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = if request.detach {
        output::resolve("launch --detach", launch_output::DETACHED_MODE)?
    } else {
        output::resolve("launch", launch_output::ATTACH_MODE)?
    };
    let runtime = Runtime::new()?;
    runtime.block_on(async move {
        let resolved = ssh.connect_workspace(request.server).await?;
        let executor = resolved.executor;
        let server = resolved.path;
        let remote = resolved.remote;
        let cluster_selection = resolved.cluster_selection;
        let route = cluster_selection
            .as_ref()
            .map(|selection| selection.route_path.join("/"));
        let mut events = executor
            .call::<shim::Launch>(shim::LaunchInput {
                server: server.clone(),
                target: request.target,
                overrides: request.overrides,
                auth: request.auth,
                launch_request_id: uuid::Uuid::new_v4().to_string(),
                no_cluster: request.no_cluster,
                cluster_child: cluster_selection
                    .as_ref()
                    .map(|selection| selection.direct_child.clone()),
            })
            .await?;
        let emit_json_events = format == OutputFormat::Json && !request.detach;
        let mut progress = (format != OutputFormat::Json).then(LaunchProgress::default);
        let mut starting = false;
        let mut launched = None;
        let mut warnings = Vec::new();
        let mut cluster_issues = Vec::new();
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
                        if emit_json_events {
                            let mut stdout = io::stdout().lock();
                            attach_output::write_event(
                                &mut stdout,
                                &AttachEvent::LaunchProgress {
                                    message,
                                    bytes_received: bytes.map(|(received, _)| received),
                                    bytes_total: bytes.and_then(|(_, total)| total),
                                },
                            )?;
                        } else if let Some(progress) = &mut progress {
                            progress.host_event(&message, bytes);
                        }
                    }
                    Some(Ok(shim::LaunchEvent::Warning(warning))) => {
                        if emit_json_events {
                            let mut stdout = io::stdout().lock();
                            attach_output::write_event(
                                &mut stdout,
                                &AttachEvent::LaunchWarning(warning.to_json()),
                            )?;
                        } else if let Some(progress) = &mut progress {
                            progress.warning(&warning);
                        }
                        warnings.push(warning);
                    }
                    Some(Ok(shim::LaunchEvent::ClusterIssue(issue))) => {
                        if emit_json_events {
                            let mut stdout = io::stdout().lock();
                            attach_output::write_event(
                                &mut stdout,
                                &AttachEvent::ClusterIssue(issue.to_json()),
                            )?;
                        } else if let Some(progress) = &mut progress {
                            progress.cluster_issue(&issue);
                        }
                        cluster_issues.push(issue);
                    }
                    Some(Ok(shim::LaunchEvent::Starting)) => {
                        starting = true;
                        if emit_json_events {
                            let mut stdout = io::stdout().lock();
                            attach_output::write_event(&mut stdout, &AttachEvent::LaunchStarting)?;
                        } else if let Some(progress) = &mut progress {
                            progress.starting();
                        }
                    }
                    Some(Ok(shim::LaunchEvent::Launched(value))) => {
                        if emit_json_events {
                            let mut stdout = io::stdout().lock();
                            attach_output::write_event(
                                &mut stdout,
                                &AttachEvent::Launched {
                                    run_id: value.reference.run_id.clone(),
                                    domain: value.domain.stable_label().to_owned(),
                                    server: value.reference.server.to_string_lossy().into_owned(),
                                    route: route.clone(),
                                    initial_cursor: value.initial_cursor,
                                    state: value.state.to_json(),
                                },
                            )?;
                        }
                        launched = Some(value);
                    }
                    Some(Err(error)) => return Err(error),
                    None => break,
                }
            }
        }
        drop(progress);
        let launched = launched.context("launch ended without a shim handle")?;
        if request.detach {
            let mut waited_snapshot = None;
            if let Some(wait_target) = request.wait {
                match shim_support::wait_until(
                    &executor,
                    &launched.reference,
                    Some(launched.domain),
                    wait_target,
                    request.wait_timeout,
                )
                .await?
                {
                    WaitOutcome::Reached(snap) => waited_snapshot = Some(snap),
                    WaitOutcome::Interrupted => {
                        return Ok(CommandOutcome::Exited(130));
                    }
                }
            }
            let out = launch_output::Output {
                launched: &launched,
                waited_snapshot: waited_snapshot.as_deref(),
                route: route.as_deref(),
                waited: request.wait.map(WaitTarget::label),
                warnings: &warnings,
                cluster_issues: &cluster_issues,
            };
            let mut stdout = io::stdout().lock();
            output::render_console_json(&mut stdout, &out, format)
                .context("failed to write detached launch result")?;
            stdout.flush()?;
            return Ok(CommandOutcome::Completed);
        }
        if let Some(selection) = cluster_selection {
            return attach::flow_cluster(
                executor,
                selection.root,
                selection.root_remote,
                selection.route_path,
                launched.reference,
                launched.domain,
                launched.initial_cursor,
                format,
                request.input_height,
            )
            .await;
        }
        attach::flow(
            executor,
            launched.reference,
            remote,
            Some(launched.domain),
            Some(launched.initial_cursor),
            None,
            format,
            request.input_height,
        )
        .await
    })
}

/// Registers non-conflicting configuration shortcut CLI options onto a single-domain `launch` command.
pub(crate) fn register_shortcuts(
    mut command: clap::Command,
    inherited: &[Arg],
    shortcuts: Vec<ConfigurationShortcut>,
) -> clap::Command {
    let (long_counts, short_counts) = shortcut_name_counts(&shortcuts);
    let (occupied_long, occupied_short) = occupied_option_names(&command, inherited);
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
        let heading = if long == Some("auth") {
            AUTH_OPTIONS_HEADING
        } else {
            OVERRIDE_OPTIONS_HEADING
        };
        let mut arg = build_shortcut_arg(
            format!("{SHORTCUT_ID_PREFIX}{}", shortcut.path),
            long,
            short,
            StyledStr::from(shortcut.help),
            shortcut.list,
            heading,
        );
        if heading == AUTH_OPTIONS_HEADING {
            arg = arg.display_order(0);
        }
        command = command.arg(arg);
    }
    command
}

const ROUTED_LONG_ID_PREFIX: &str = "configuration:long:";
const ROUTED_SHORT_ID_PREFIX: &str = "configuration:short:";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ShortcutKey {
    Long(&'static str),
    Short(char),
}

impl ShortcutKey {
    fn from_names(long: Option<&'static str>, short: Option<char>) -> Option<Self> {
        long.map(Self::Long).or_else(|| short.map(Self::Short))
    }

    fn arg_id(self) -> String {
        match self {
            Self::Long(name) => format!("{ROUTED_LONG_ID_PREFIX}{name}"),
            Self::Short(ch) => format!("{ROUTED_SHORT_ID_PREFIX}{ch}"),
        }
    }
}

struct RoutedShortcutEntry {
    key: ShortcutKey,
    long: Option<&'static str>,
    short: Option<char>,
    help: StyledStr,
    list: bool,
    heading: &'static str,
}

/// Registers auto-routed `launch` shortcuts into functional groups:
/// `-A`/`--auth` joins `Auth options`; all other shortcuts stay under `Override options`
/// with highlighted `[Minecraft Server Only]` / `[Velocity Node Only]` tags when supported
/// by only one domain.
pub(crate) fn register_routed_shortcuts(
    mut command: clap::Command,
    inherited: &[Arg],
    server_shortcuts: Vec<ConfigurationShortcut>,
    node_shortcuts: Vec<ConfigurationShortcut>,
) -> clap::Command {
    let (server_long_counts, server_short_counts) = shortcut_name_counts(&server_shortcuts);
    let (node_long_counts, node_short_counts) = shortcut_name_counts(&node_shortcuts);
    let (occupied_long, occupied_short) = occupied_option_names(&command, inherited);

    let mut resolved_node = HashMap::new();
    let mut node_order = Vec::new();
    for shortcut in node_shortcuts {
        let long = shortcut
            .command
            .filter(|name| node_long_counts[name] == 1 && !occupied_long.contains(*name));
        let short = shortcut
            .command_short
            .filter(|name| node_short_counts[name] == 1 && !occupied_short.contains(name));
        let Some(key) = ShortcutKey::from_names(long, short) else {
            continue;
        };
        node_order.push(key);
        resolved_node.insert(key, (shortcut, long, short));
    }

    let mut entries = Vec::new();
    let mut matched_node = HashSet::new();
    for shortcut in server_shortcuts {
        let long = shortcut
            .command
            .filter(|name| server_long_counts[name] == 1 && !occupied_long.contains(*name));
        let short = shortcut
            .command_short
            .filter(|name| server_short_counts[name] == 1 && !occupied_short.contains(name));
        let Some(key) = ShortcutKey::from_names(long, short) else {
            continue;
        };
        let (heading, help, list, merged_short) =
            if let Some((node_shortcut, _, node_short)) = resolved_node.get(&key) {
                matched_node.insert(key);
                let help = if shortcut.help == node_shortcut.help {
                    StyledStr::from(shortcut.help)
                } else if long == Some("port") {
                    StyledStr::from("Port on which the Minecraft server or Velocity proxy listens.")
                } else {
                    StyledStr::from(format!("{} (Velocity: {})", shortcut.help, node_shortcut.help))
                };
                let merged_short = match (short, *node_short) {
                    (Some(a), Some(b)) if a == b => Some(a),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    _ => None,
                };
                let heading = if long == Some("auth") {
                    AUTH_OPTIONS_HEADING
                } else {
                    OVERRIDE_OPTIONS_HEADING
                };
                (
                    heading,
                    help,
                    shortcut.list || node_shortcut.list,
                    merged_short,
                )
            } else {
                let text = shortcut.help.trim_end_matches('.');
                let badge = help::SERVER_ONLY_TAG;
                (
                    OVERRIDE_OPTIONS_HEADING,
                    help::inline(&rich!("{text} [{badge}](warning)")),
                    shortcut.list,
                    short,
                )
            };
        entries.push(RoutedShortcutEntry {
            key,
            long,
            short: merged_short,
            help,
            list,
            heading,
        });
    }

    for key in node_order {
        if matched_node.contains(&key) {
            continue;
        }
        if let Some((shortcut, long, short)) = resolved_node.remove(&key) {
            let text = shortcut.help.trim_end_matches('.');
            let badge = help::NODE_ONLY_TAG;
            entries.push(RoutedShortcutEntry {
                key,
                long,
                short,
                help: help::inline(&rich!("{text} [{badge}](warning)")),
                list: shortcut.list,
                heading: OVERRIDE_OPTIONS_HEADING,
            });
        }
    }

    let mut cross_short_counts = HashMap::new();
    for entry in &entries {
        if let Some(short) = entry.short {
            *cross_short_counts.entry(short).or_insert(0usize) += 1;
        }
    }

    for entry in entries {
        let short = entry
            .short
            .filter(|ch| cross_short_counts.get(ch).copied() == Some(1));
        if entry.long.is_none() && short.is_none() {
            continue;
        }
        let mut arg = build_shortcut_arg(
            entry.key.arg_id(),
            entry.long,
            short,
            entry.help,
            entry.list,
            entry.heading,
        );
        if entry.heading == AUTH_OPTIONS_HEADING {
            arg = arg.display_order(0);
        }
        command = command.arg(arg);
    }

    command
}

/// Extracts matched dynamic shortcut CLI arguments registered by [`register_routed_shortcuts`].
pub(crate) fn extract_routed_shortcuts(matches: &ArgMatches) -> Vec<ShortcutOverride> {
    matches
        .ids()
        .filter_map(|id| {
            let key = id
                .as_str()
                .strip_prefix(ROUTED_LONG_ID_PREFIX)
                .or_else(|| id.as_str().strip_prefix(ROUTED_SHORT_ID_PREFIX))?;
            let value = matches.get_one::<String>(id.as_str())?;
            Some(ShortcutOverride {
                key: key.to_owned(),
                value: value.clone(),
            })
        })
        .collect()
}

/// Extracts matched dynamic shortcut CLI arguments as domain-neutral [`ShortcutOverride`] entries.
pub(crate) fn extract_shortcuts(
    matches: &ArgMatches,
    shortcuts: &[ConfigurationShortcut],
) -> Vec<ShortcutOverride> {
    let (long_counts, short_counts) = shortcut_name_counts(shortcuts);
    matches
        .ids()
        .filter_map(|id| {
            let path = id.as_str().strip_prefix(SHORTCUT_ID_PREFIX)?;
            let value = matches.get_one::<String>(id.as_str())?;
            let key = shortcuts
                .iter()
                .find(|shortcut| shortcut.path == path)
                .and_then(|shortcut| {
                    shortcut
                        .command
                        .filter(|name| long_counts.get(name).copied() == Some(1))
                        .map(str::to_owned)
                        .or_else(|| {
                            shortcut
                                .command_short
                                .filter(|name| short_counts.get(name).copied() == Some(1))
                                .map(|ch| ch.to_string())
                        })
                })
                .unwrap_or_else(|| path.to_owned());
            Some(ShortcutOverride {
                key,
                value: value.clone(),
            })
        })
        .collect()
}

fn shortcut_name_counts(
    shortcuts: &[ConfigurationShortcut],
) -> (HashMap<&'static str, usize>, HashMap<char, usize>) {
    let mut long_counts = HashMap::new();
    let mut short_counts = HashMap::new();
    for shortcut in shortcuts {
        if let Some(long) = shortcut.command {
            *long_counts.entry(long).or_insert(0usize) += 1;
        }
        if let Some(short) = shortcut.command_short {
            *short_counts.entry(short).or_insert(0usize) += 1;
        }
    }
    (long_counts, short_counts)
}

fn occupied_option_names(
    command: &clap::Command,
    inherited: &[Arg],
) -> (HashSet<String>, HashSet<char>) {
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
    (occupied_long, occupied_short)
}

fn build_shortcut_arg(
    id: String,
    long: Option<&'static str>,
    short: Option<char>,
    help: StyledStr,
    list: bool,
    heading: &'static str,
) -> Arg {
    let mut arg = Arg::new(id)
        .action(ArgAction::Set)
        .num_args(1)
        .help(help)
        .help_heading(heading)
        .value_name(if list { "ARGUMENT" } else { "VALUE" })
        .allow_hyphen_values(list);
    if let Some(long) = long {
        arg = arg.long(long);
    }
    if let Some(short) = short {
        arg = arg.short(short);
    }
    arg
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
        let shortcuts = vec![
            field("server.port", Some("shared"), Some('p')),
            field("jvm.gc.parallelThreads", Some("shared"), Some('q')),
            field("java.executable", Some("java"), Some('x')),
            field("server.world", Some("world"), Some('x')),
        ];
        let argv = register_shortcuts(
            clap::Command::new("launch"),
            &[Arg::new("ancestor").long("parent").alias("world")],
            shortcuts.clone(),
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
        let extracted = extract_shortcuts(&matched, &shortcuts);
        assert!(extracted.contains(&ShortcutOverride {
            key: "p".into(),
            value: "25565".into(),
        }));
        assert!(extracted.contains(&ShortcutOverride {
            key: "q".into(),
            value: "2".into(),
        }));
        assert!(extracted.contains(&ShortcutOverride {
            key: "java".into(),
            value: "java".into(),
        }));
        for option in ["--shared", "-x", "--world"] {
            let error = argv
                .clone()
                .try_get_matches_from(["launch", option, "1"])
                .unwrap_err();
            assert_eq!(error.kind(), clap::error::ErrorKind::UnknownArgument);
        }
    }
}
