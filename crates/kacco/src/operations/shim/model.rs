//! Transport models shared by Host shim operations, private shim IPC, and terminal flows.

use std::{net::SocketAddr, num::NonZeroU16, path::PathBuf};

use anyhow::{Result, bail, ensure};
use kacco_exec::error::ErrorReport;
use kacco_lib::local::{
    managed::{
        authlib_injector::JarPolicy,
        log::LogDialect,
        overrides::{ConfigFields, ConfigurationOverrides},
        restart::ExitKind,
    },
    mc::server::{
        config::{ConfigurationOverrides as ServerOverrides, ServerConfig},
        properties::RconEndpointConfig,
    },
    node::config::{NodeConfig, NodeOverrides},
};
pub use kacco_lib::local::{
    managed::process::LaunchExit,
    mc::{
        crash_report::{CrashReportAnalysis, CrashReportType},
        server::config::{JvmOptionSource, JvmOverrideWarning},
    },
};
use serde::{Deserialize, Serialize};

pub use crate::cluster::{ClusterChildRef, ClusterIssue};
use crate::workspace::HostDomain;

/// Managed Java runtime profile controlling log dialect, port resolution, RCON support,
/// and graceful shutdown command resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeProfile {
    #[default]
    MinecraftServer,
    Velocity,
}

impl RuntimeProfile {
    pub const fn from_domain(domain: HostDomain) -> Self {
        match domain {
            HostDomain::Server => Self::MinecraftServer,
            HostDomain::Node => Self::Velocity,
        }
    }

    pub const fn domain(self) -> HostDomain {
        match self {
            Self::MinecraftServer => HostDomain::Server,
            Self::Velocity => HostDomain::Node,
        }
    }

    pub const fn log_dialect(self) -> LogDialect {
        match self {
            Self::MinecraftServer => LogDialect::MinecraftServer,
            Self::Velocity => LogDialect::Velocity,
        }
    }

    pub const fn graceful_stop_command(self) -> &'static str {
        match self {
            Self::MinecraftServer => "stop",
            Self::Velocity => "shutdown",
        }
    }

    /// Recognizes literal console commands that request graceful shutdown for this runtime profile.
    pub fn is_stop_command(self, text: &str) -> bool {
        let trimmed = text.trim();
        match self {
            Self::MinecraftServer => trimmed.strip_prefix('/').unwrap_or(trimmed) == "stop",
            Self::Velocity => {
                let Some(first) = trimmed.split_whitespace().next() else {
                    return false;
                };
                let cmd = first.strip_prefix('/').unwrap_or(first);
                cmd.eq_ignore_ascii_case("shutdown") || cmd.eq_ignore_ascii_case("end")
            }
        }
    }
}

/// Structured command payload dispatched through `shim.command`.
///
/// Frontends use [`Self::GracefulStop`] for `stop`, `@stop`, and `Ctrl+C` so the owning Host
/// shim resolves `"stop"` (Minecraft Server) or `"shutdown"` (Velocity) from its [`RuntimeProfile`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "text", rename_all = "snake_case")]
pub enum CommandPayload {
    Literal(String),
    GracefulStop,
}

impl CommandPayload {
    pub fn literal(text: impl Into<String>) -> Self {
        Self::Literal(text.into())
    }
}

/// Domain-neutral launch configuration overrides bound on the Host after resolving [`HostDomain`].
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LaunchOverrides {
    /// Raw `-O`/`--override` assignments (`key=value`, `key:=value`, `key+value`, `key+=value`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub assignments: Vec<String>,
    /// Composite `-m`/`--memory` specification (`MAXIMUM` or `INITIAL:MAXIMUM`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory: Option<MemorySpec>,
    /// CLI shortcut overrides (e.g. `"java"`, `"gc"`, `"extra"`, `"port"`, `"world"`, `"auth"`,
    /// or concrete schema field paths) bound against the resolved workspace schema.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shortcuts: Vec<ShortcutOverride>,
}

impl LaunchOverrides {
    pub fn is_empty(&self) -> bool {
        self.assignments.is_empty() && self.memory.is_none() && self.shortcuts.is_empty()
    }

    /// Binds domain-neutral overrides into Minecraft Server `conf.toml` overrides.
    pub fn bind_server(&self) -> Result<ServerOverrides> {
        let mut overrides = ServerOverrides::default();
        for assignment in &self.assignments {
            overrides.parse(assignment)?;
        }
        if let Some(memory) = &self.memory {
            memory.validate()?;
            if let Some(initial) = &memory.initial {
                overrides.set("jvm.heap.initial", initial.as_str())?;
            }
            overrides.set("jvm.heap.maximum", memory.maximum.as_str())?;
        }
        for shortcut in &self.shortcuts {
            apply_shortcut::<ServerConfig>(&mut overrides, shortcut, HostDomain::Server)?;
        }
        Ok(overrides)
    }

    /// Binds domain-neutral overrides into Velocity `node.toml` overrides, rejecting
    /// Minecraft Server-only options explicitly.
    pub fn bind_node(&self) -> Result<NodeOverrides> {
        let mut overrides = NodeOverrides::default();
        for assignment in &self.assignments {
            overrides.parse(assignment)?;
        }
        if let Some(memory) = &self.memory {
            memory.validate()?;
            if let Some(initial) = &memory.initial {
                overrides.set("jvm.initialHeap", initial.as_str())?;
            }
            overrides.set("jvm.maximumHeap", memory.maximum.as_str())?;
        }
        for shortcut in &self.shortcuts {
            apply_shortcut::<NodeConfig>(&mut overrides, shortcut, HostDomain::Node)?;
        }
        Ok(overrides)
    }
}

/// Composite JVM heap override (`MAXIMUM` or `INITIAL:MAXIMUM`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemorySpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial: Option<String>,
    pub maximum: String,
}

impl MemorySpec {
    /// Splits `MAXIMUM` or `INITIAL:MAXIMUM` for `-m`/`--memory`.
    pub fn parse(raw: &str) -> Result<Self> {
        if let Some((initial, maximum)) = raw.split_once(':') {
            ensure!(
                !initial.is_empty() && !maximum.is_empty() && !maximum.contains(':'),
                "memory must be MAXIMUM or INITIAL:MAXIMUM"
            );
            Ok(Self {
                initial: Some(initial.to_owned()),
                maximum: maximum.to_owned(),
            })
        } else {
            ensure!(!raw.is_empty(), "memory must be MAXIMUM or INITIAL:MAXIMUM");
            Ok(Self {
                initial: None,
                maximum: raw.to_owned(),
            })
        }
    }

    fn validate(&self) -> Result<()> {
        if let Some(initial) = &self.initial {
            ensure!(
                !initial.is_empty() && !initial.contains(':'),
                "memory must be MAXIMUM or INITIAL:MAXIMUM"
            );
        }
        ensure!(
            !self.maximum.is_empty() && !self.maximum.contains(':'),
            "memory must be MAXIMUM or INITIAL:MAXIMUM"
        );
        Ok(())
    }
}

/// One CLI shortcut override (`-j`/`--java`, `-G`/`--gc`, `-E`/`--extra`, `-p`/`--port`,
/// `--world`, `-A`/`--auth`, or a concrete schema field path).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShortcutOverride {
    pub key: String,
    pub value: String,
}

fn apply_shortcut<C: ConfigFields>(
    overrides: &mut ConfigurationOverrides<C>,
    shortcut: &ShortcutOverride,
    domain: HostDomain,
) -> Result<()> {
    let key = shortcut.key.as_str();
    if C::field(key).is_some() {
        return overrides.set_shortcut(key, &shortcut.value);
    }
    if let Some(path) = resolve_shortcut_name::<C>(key)? {
        return overrides.set_shortcut(&path, &shortcut.value);
    }
    if domain == HostDomain::Node
        && let Some(server_flag) = server_only_shortcut_label(key)
    {
        bail!(
            "option {server_flag} is only supported for Minecraft Server workspaces, not Velocity Node workspaces"
        );
    }
    bail!(
        "unknown configuration option {key:?} for {} workspace",
        domain.label()
    )
}

fn resolve_shortcut_name<C: ConfigFields>(name: &str) -> Result<Option<String>> {
    let short = name.chars().next().filter(|ch| ch.len_utf8() == name.len());
    let mut matches = Vec::new();
    for shortcut in ConfigurationOverrides::<C>::shortcuts() {
        if shortcut.command == Some(name)
            || short.is_some_and(|ch| shortcut.command_short == Some(ch))
        {
            matches.push(shortcut.path);
        }
    }
    match matches.len() {
        0 => Ok(None),
        1 => Ok(matches.pop()),
        _ => bail!(
            "ambiguous configuration shortcut {name:?}; use one of: {}",
            matches.join(", ")
        ),
    }
}

fn server_only_shortcut_label(key: &str) -> Option<String> {
    let short = key.chars().next().filter(|ch| ch.len_utf8() == key.len());
    for shortcut in ServerOverrides::shortcuts() {
        if shortcut.path == key
            || shortcut.command == Some(key)
            || short.is_some_and(|ch| shortcut.command_short == Some(ch))
        {
            if let Some(long) = shortcut.command {
                return Some(format!("--{long}"));
            }
            if let Some(short) = shortcut.command_short {
                return Some(format!("-{short}"));
            }
            return Some(shortcut.path);
        }
    }
    None
}

/// Shared authentication and download mirror options for Minecraft Server and Velocity Node launches.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthLaunchOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_jar_policy: Option<JarPolicy>,
    #[serde(default)]
    pub mirror_overrides: crate::config::MirrorOverrides,
}

impl AuthLaunchOptions {
    pub fn is_empty(&self) -> bool {
        self.auth_jar_policy.is_none() && self.mirror_overrides.is_empty()
    }
}

/// Minecraft Server-only launch options carried by [`LaunchTarget::Server`] and validated
/// against resolved [`HostDomain`] when carried by [`LaunchTarget::Auto`].
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerLaunchOptions {
    /// `None` resolves to Host `backend/server.toml` `[defaults].communication`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub communication: Option<Communication>,
    /// When true, rejects workspaces without RCON support before spawning Java (used for `-D -w rcon`).
    #[serde(default)]
    pub require_rcon_support: bool,
}

impl ServerLaunchOptions {
    pub fn is_empty(&self) -> bool {
        self.communication.is_none() && !self.require_rcon_support
    }
}

/// Domain-typed launch routing mode sent to `shim.launch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum LaunchTarget {
    /// Top-level auto-routing `mcpm launch`: resolves domain on Host and rejects Server-only
    /// options when the target resolves to a Velocity Node.
    Auto {
        #[serde(default)]
        server_options: ServerLaunchOptions,
    },
    /// Explicit Minecraft Server launch.
    Server {
        #[serde(default)]
        options: ServerLaunchOptions,
    },
    /// Explicit Velocity Node launch (structurally incapable of carrying Server-only options).
    Node,
}

impl LaunchTarget {
    pub const fn expected_domain(&self) -> Option<HostDomain> {
        match self {
            Self::Auto { .. } => None,
            Self::Server { .. } => Some(HostDomain::Server),
            Self::Node => Some(HostDomain::Node),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchInput {
    pub server: PathBuf,
    pub target: LaunchTarget,
    #[serde(default)]
    pub overrides: LaunchOverrides,
    #[serde(default, skip_serializing_if = "AuthLaunchOptions::is_empty")]
    pub auth: AuthLaunchOptions,
    pub launch_request_id: String,
    /// When true on a Velocity Node with `[cluster]`, skips cluster orchestration and starts
    /// only the Velocity node itself. Rejected on Minecraft Server workspaces.
    #[serde(default)]
    pub no_cluster: bool,
    /// When launched via `@route[/subroute...]`, identifies the running direct parent Velocity
    /// node and route so port allocation, `LaunchOrigin::Cluster`, and parent route reload stay
    /// synchronized with `[cluster]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cluster_child: Option<ClusterChildRef>,
}

#[derive(Serialize, Deserialize)]
pub enum LaunchEvent {
    Progress {
        message: String,
        bytes: Option<(u64, Option<u64>)>,
    },
    /// Non-blocking configuration warning observed during launch preparation.
    Warning(JvmOverrideWarning),
    /// Non-fatal child-level cluster orchestration issue (sibling children continue).
    ClusterIssue(ClusterIssue),
    /// Preparation finished and validated; Host is entering the shim spawn window.
    Starting,
    Launched(Launched),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Launched {
    pub reference: ShimRef,
    pub domain: HostDomain,
    pub initial_cursor: u64,
    pub state: State,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShimRef {
    pub server: PathBuf,
    pub run_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InspectInput {
    pub server: Option<PathBuf>,
    pub run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
}

/// Domain-scoped command channel state; single source of truth for a [`Snapshot`]'s domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "domain", rename_all = "snake_case")]
pub enum RuntimeChannel {
    Server {
        communication: Communication,
        actual: Channel,
    },
    Node,
}

impl RuntimeChannel {
    pub const fn domain(self) -> HostDomain {
        match self {
            Self::Server { .. } => HostDomain::Server,
            Self::Node => HostDomain::Node,
        }
    }

    pub const fn actual_channel(self) -> Channel {
        match self {
            Self::Server { actual, .. } => actual,
            Self::Node => Channel::Stdin,
        }
    }

    pub const fn communication(self) -> Option<Communication> {
        match self {
            Self::Server { communication, .. } => Some(communication),
            Self::Node => None,
        }
    }
}

/// Origin describing how a managed Java run was started.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LaunchOrigin {
    #[default]
    Direct,
    Cluster {
        parent: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent_run_id: Option<String>,
        route: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub reference: ShimRef,
    pub state: State,
    pub channel: RuntimeChannel,
    pub logs: CursorRange,
    #[serde(default)]
    pub origin: LaunchOrigin,
}

impl Snapshot {
    pub fn domain(&self) -> HostDomain {
        self.channel.domain()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullStatusInput {
    pub server: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
}

#[expect(
    clippy::large_enum_variant,
    reason = "One snapshot per query; keep the managed result inline to avoid a heap allocation"
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum FullStatusOutput {
    NoManagedRun { server: PathBuf, domain: HostDomain },
    Managed(FullStatusSnapshot),
}

impl FullStatusOutput {
    pub fn domain(&self) -> HostDomain {
        match self {
            Self::NoManagedRun { domain, .. } => *domain,
            Self::Managed(full) => full.snapshot.domain(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullStatusSnapshot {
    pub snapshot: Snapshot,
    /// Absent when the status came from a finished receipt.
    pub live: Option<LiveRuntimeStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveRuntimeStatus {
    pub listeners: usize,
    pub process: Option<LiveProcessStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveProcessStatus {
    pub pid: u32,
    pub uptime_ms: u64,
    pub endpoints: LiveEndpoints,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedPort<S> {
    pub port: NonZeroU16,
    pub source: S,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerPortSource {
    Argument,
    Properties,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodePortSource {
    Argument,
    VelocityToml,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NetworkStatus<E> {
    Observed {
        endpoints: E,
        java_listen: Vec<SocketAddr>,
    },
    Unavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerObservedEndpoints {
    pub game_listen: Vec<SocketAddr>,
    /// `None` when RCON is not configured or its host could not be resolved.
    pub rcon_listen: Option<Vec<SocketAddr>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeObservedEndpoints {
    pub proxy_listen: Vec<SocketAddr>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "domain", rename_all = "snake_case")]
pub enum LiveEndpoints {
    Server {
        game_port: Option<PlannedPort<ServerPortSource>>,
        rcon_config: RconEndpointConfig,
        network: NetworkStatus<ServerObservedEndpoints>,
    },
    Node {
        proxy_port: Option<PlannedPort<NodePortSource>>,
        network: NetworkStatus<NodeObservedEndpoints>,
    },
}

impl LiveEndpoints {
    pub const fn domain(&self) -> HostDomain {
        match self {
            Self::Server { .. } => HostDomain::Server,
            Self::Node { .. } => HostDomain::Node,
        }
    }
}

/// Best-effort Minecraft Server runtime lifecycle parsed from console logs and process exit state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerStage {
    StartingOrUnknown,
    GeneratingChunks(u8),
    Done,
    Stopping,
    Exited,
}

/// Best-effort Velocity Node runtime lifecycle parsed from console logs and process exit state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeStage {
    Starting,
    Done,
    Stopping,
    Exited,
}

/// Domain-scoped live runtime state carried by [`State::Running`] and [`State::Stopping`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "domain", rename_all = "snake_case")]
pub enum RuntimeState {
    Server {
        stage: ServerStage,
        rcon: RconStatus,
    },
    Node {
        stage: NodeStage,
    },
}

impl RuntimeState {
    pub const fn domain(self) -> HostDomain {
        match self {
            Self::Server { .. } => HostDomain::Server,
            Self::Node { .. } => HostDomain::Node,
        }
    }

    pub const fn is_done(self) -> bool {
        matches!(
            self,
            Self::Server {
                stage: ServerStage::Done,
                ..
            } | Self::Node {
                stage: NodeStage::Done,
            }
        )
    }

    pub const fn is_stopping(self) -> bool {
        matches!(
            self,
            Self::Server {
                stage: ServerStage::Stopping,
                ..
            } | Self::Node {
                stage: NodeStage::Stopping,
            }
        )
    }

    pub const fn is_exited(self) -> bool {
        matches!(
            self,
            Self::Server {
                stage: ServerStage::Exited,
                ..
            } | Self::Node {
                stage: NodeStage::Exited,
            }
        )
    }

    pub const fn server_stage(self) -> Option<ServerStage> {
        match self {
            Self::Server { stage, .. } => Some(stage),
            Self::Node { .. } => None,
        }
    }

    pub const fn node_stage(self) -> Option<NodeStage> {
        match self {
            Self::Server { .. } => None,
            Self::Node { stage } => Some(stage),
        }
    }

    pub const fn rcon(self) -> Option<RconStatus> {
        match self {
            Self::Server { rcon, .. } => Some(rcon),
            Self::Node { .. } => None,
        }
    }
}

/// Lifecycle state of the managed Java process; state-specific data lives strictly on its variant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum State {
    /// Java is running; `runtime` tracks domain-scoped startup progress and (for Server) RCON state.
    Running { runtime: RuntimeState },
    /// Graceful stop was requested; Java is shutting down.
    Stopping { runtime: RuntimeState },
    /// Force-kill was requested (`@kill` / second Ctrl+C).
    Killing,
    /// Java exited and matched a restart rule; waiting for the configured delay before respawning.
    Restarting {
        previous_exit: ExitReason,
        rule: String,
        attempt: u32,
        delay_ms: u64,
        /// Remaining delay when the snapshot was taken, used by newly attached clients as initial seed.
        remaining_ms: u64,
    },
    /// Java has exited with an authoritative exit classification.
    Exited { reason: ExitReason },
}

impl State {
    pub fn is_exited(&self) -> bool {
        matches!(self, Self::Exited { .. })
    }

    pub fn exit_reason(&self) -> Option<&ExitReason> {
        match self {
            Self::Exited { reason } => Some(reason),
            _ => None,
        }
    }

    pub fn runtime(&self) -> Option<RuntimeState> {
        match self {
            Self::Running { runtime } | Self::Stopping { runtime } => Some(*runtime),
            Self::Killing | Self::Restarting { .. } | Self::Exited { .. } => None,
        }
    }

    pub fn is_done(&self) -> bool {
        matches!(self, Self::Running { runtime } if runtime.is_done())
    }

    pub fn is_stopping(&self) -> bool {
        match self {
            Self::Running { runtime } => runtime.is_stopping(),
            Self::Stopping { .. } | Self::Killing => true,
            Self::Restarting { .. } | Self::Exited { .. } => false,
        }
    }

    pub fn rcon_status(&self) -> Option<RconStatus> {
        self.runtime().and_then(RuntimeState::rcon)
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Running { .. } => "Running",
            Self::Stopping { .. } => "Stopping",
            Self::Killing => "Killing",
            Self::Restarting { .. } => "Restarting",
            Self::Exited { .. } => "Exited",
        }
    }
}

/// Crash report detected from console logs and its Host-side analysis outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedCrashReport {
    pub path: String,
    pub analysis: Result<CrashReportAnalysis, ErrorReport>,
}

impl DetectedCrashReport {
    pub fn is_watchdog(&self) -> bool {
        matches!(
            &self.analysis,
            Ok(analysis) if analysis.report_type == CrashReportType::Watchdog
        )
    }
}

/// Classified termination reason of the managed Java process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExitReason {
    /// Java exited cleanly with code 0 and no crash report was detected.
    Exited,
    /// Java exited with a non-zero exit code, a non-`SIGKILL` signal, or after saving a crash report.
    Crashed {
        code: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        crash_reports: Vec<DetectedCrashReport>,
    },
    /// Java was terminated by kacco (`@kill` / `Kill` RPC).
    #[serde(alias = "killed_by_mcpm", alias = "KilledByMcpm")]
    KilledByKacco { exit: LaunchExit },
    /// Java was terminated externally by `SIGKILL`.
    KilledByUser,
}

impl ExitReason {
    /// POSIX `SIGKILL` signal number, invariant across Unix hosts and cross-OS clients.
    pub const SIGKILL: i32 = ExitKind::SIGKILL;

    /// Classifies Java's process exit from the raw wait outcome, whether kacco invoked kill,
    /// and any crash reports detected and analysed on the Host.
    pub fn from_launch_exit(
        exit: LaunchExit,
        killed_by_kacco: bool,
        crash_reports: Vec<DetectedCrashReport>,
    ) -> Self {
        let has_valid_crash_report = crash_reports.iter().any(|report| report.analysis.is_ok());
        match ExitKind::classify(exit, killed_by_kacco, has_valid_crash_report) {
            ExitKind::Exit => Self::Exited,
            ExitKind::Crash => Self::Crashed {
                code: exit.shell_code(),
                crash_reports,
            },
            ExitKind::KilledByKacco => Self::KilledByKacco { exit },
            ExitKind::KilledByUser => Self::KilledByUser,
        }
    }

    /// Fallback classification when reading legacy receipts that only stored `exit_code`.
    pub(crate) fn from_legacy_code(code: u32) -> Self {
        if code == 0 {
            Self::Exited
        } else {
            Self::Crashed {
                code,
                crash_reports: Vec::new(),
            }
        }
    }

    /// Shell-compatible exit code propagated by frontends.
    pub fn shell_code(&self) -> u32 {
        match self {
            Self::Exited => 0,
            Self::Crashed { code, .. } => *code,
            Self::KilledByKacco { exit } => exit.shell_code(),
            Self::KilledByUser => LaunchExit::Signal(Self::SIGKILL).shell_code(),
        }
    }
}

/// One persistent status subscription, with event-driven snapshots and periodic liveness updates.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusInput {
    pub reference: ShimRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    /// `None` resolves to Host `backend/shim.toml` `[runtime].status_interval`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_ms: Option<u64>,
}

impl StatusInput {
    pub const DEFAULT_INTERVAL_MS: u64 = 1000;
    pub fn interval(&self) -> std::time::Duration {
        self.interval_with_default(Self::DEFAULT_INTERVAL_MS)
    }
    pub fn interval_with_default(&self, default_ms: u64) -> std::time::Duration {
        let ms = self.interval_ms.unwrap_or(default_ms);
        std::time::Duration::from_millis(ms.clamp(100, 60_000))
    }
    /// Allow scheduling/transport slack, but do not leave a silent half-open Channel unbounded.
    pub fn timeout(&self) -> std::time::Duration {
        self.timeout_with_default(Self::DEFAULT_INTERVAL_MS)
    }
    pub fn timeout_with_default(&self, default_ms: u64) -> std::time::Duration {
        self.interval_with_default(default_ms) * 3 + std::time::Duration::from_secs(2)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandInput {
    pub reference: ShimRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    pub listener_id: String,
    pub visibility: CommandVisibility,
    pub command_id: String,
    pub payload: CommandPayload,
    /// When true, refuse falling back to Java stdin if RCON is unavailable (Server only).
    #[serde(default)]
    pub require_rcon: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandResult {
    pub status: CommandStatus,
    pub channel: Channel,
    pub output: Option<String>,
    pub result: CommandOutcome,
    pub diagnostic: Option<String>,
}

/// Internal help responses remain private to their requesting frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandVisibility {
    User,
    Internal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandsInput {
    pub reference: ShimRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
}

/// Ready establishes the live-only subscription boundary; Done follows final results.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CommandEvent {
    Ready,
    Completed {
        listener_id: String,
        command_id: String,
        text: String,
        result: CommandResult,
    },
    Gap {
        missed: u64,
    },
    Done,
}

/// Maximum source read block and maximum payload in one log batch (1 MiB).
pub const MAX_LOG_BLOCK_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogsInput {
    pub reference: ShimRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    pub cursor: Option<u64>,
    pub tail: Option<usize>,
    pub max_bytes: usize,
    pub max_items: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogBatch {
    pub batch: Vec<LogChunk>,
    pub next_cursor: u64,
    pub gap: Option<Gap>,
    pub finished: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogChunk {
    pub seq: u64,
    pub source: Source,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Gap {
    pub from: u64,
    pub to: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CursorRange {
    pub oldest: u64,
    pub latest: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlInput {
    pub reference: ShimRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    pub listener_id: String,
    pub command_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KillResult {
    Accepted,
    AlreadyExited,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Communication {
    #[default]
    Auto,
    Rcon,
    Stdin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Rcon,
    Stdin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Stdout,
    Stderr,
}

/// RCON availability and live connection evidence, independent of the launch policy label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RconStatus {
    Unavailable,
    Unknown,
    Connected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandStatus {
    Accepted,
    Exited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandOutcome {
    Completed,
    Sent,
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_profile_stop_words_and_launch_override_binding_match_domain_contracts() {
        assert_eq!(RuntimeProfile::MinecraftServer.graceful_stop_command(), "stop");
        assert_eq!(RuntimeProfile::Velocity.graceful_stop_command(), "shutdown");

        assert!(RuntimeProfile::MinecraftServer.is_stop_command("stop"));
        assert!(RuntimeProfile::MinecraftServer.is_stop_command("  /stop "));
        assert!(!RuntimeProfile::MinecraftServer.is_stop_command("stop now"));
        assert!(!RuntimeProfile::MinecraftServer.is_stop_command("shutdown"));

        for text in ["shutdown", "/shutdown", "  SHUTDOWN reason", "end", "/End now"] {
            assert!(RuntimeProfile::Velocity.is_stop_command(text), "{text:?}");
        }
        for text in ["", "stop", "shutdownnow", "ending", "velocity info"] {
            assert!(!RuntimeProfile::Velocity.is_stop_command(text), "{text:?}");
        }

        // Domain-neutral launch overrides bind to both ServerConfig and NodeConfig schemas.
        let shared = LaunchOverrides {
            assignments: vec![],
            memory: Some(MemorySpec::parse("512M:2G").unwrap()),
            shortcuts: vec![
                ShortcutOverride {
                    key: "java".into(),
                    value: "/opt/jdk21/bin/java".into(),
                },
                ShortcutOverride {
                    key: "gc".into(),
                    value: "g1".into(),
                },
                ShortcutOverride {
                    key: "port".into(),
                    value: "25577".into(),
                },
                ShortcutOverride {
                    key: "extra".into(),
                    value: "-XX:+AlwaysPreTouch".into(),
                },
            ],
        };
        let server_bound = shared.bind_server().unwrap();
        let mut server_cfg = ServerConfig::default();
        server_bound.apply(&mut server_cfg).unwrap();
        assert_eq!(server_cfg.java.executable.as_deref(), Some("/opt/jdk21/bin/java"));
        assert_eq!(server_cfg.jvm.heap.initial.as_deref(), Some("512M"));
        assert_eq!(server_cfg.jvm.heap.maximum.as_deref(), Some("2G"));
        assert_eq!(server_cfg.server.port, Some(25577));
        assert_eq!(server_cfg.jvm.extra_arguments, vec!["-XX:+AlwaysPreTouch"]);

        let node_bound = shared.bind_node().unwrap();
        let mut node_cfg = NodeConfig::with_entry(kacco_lib::local::node::config::JavaEntry::Jar {
            path: "velocity.jar".into(),
        });
        node_bound.apply(&mut node_cfg).unwrap();
        assert_eq!(node_cfg.java.executable.as_deref(), Some("/opt/jdk21/bin/java"));
        assert_eq!(node_cfg.jvm.initial_heap.as_deref(), Some("512M"));
        assert_eq!(node_cfg.jvm.maximum_heap.as_deref(), Some("2G"));
        assert_eq!(node_cfg.proxy.port, Some(25577));
        assert_eq!(node_cfg.jvm.extra_arguments, vec!["-XX:+AlwaysPreTouch"]);

        // Server-only shortcuts and fields are rejected cleanly on Node.
        let server_only_shortcut = LaunchOverrides {
            shortcuts: vec![ShortcutOverride {
                key: "world".into(),
                value: "overworld".into(),
            }],
            ..LaunchOverrides::default()
        };
        assert!(server_only_shortcut.bind_server().is_ok());
        let err = server_only_shortcut.bind_node().unwrap_err();
        assert!(err.to_string().contains("--world"), "{err:#}");

        let server_only_field = LaunchOverrides {
            assignments: vec!["server.world=overworld".into()],
            ..LaunchOverrides::default()
        };
        assert!(server_only_field.bind_server().is_ok());
        assert!(server_only_field.bind_node().is_err());

        let node_only_field = LaunchOverrides {
            assignments: vec!["jvm.maxDirectMemory=512M".into()],
            ..LaunchOverrides::default()
        };
        assert!(node_only_field.bind_node().is_ok());
        assert!(node_only_field.bind_server().is_err());
    }

    #[test]
    fn classifies_java_exit_reasons_and_shell_codes() {
        assert_eq!(
            ExitReason::from_launch_exit(LaunchExit::Code(0), false, vec![]),
            ExitReason::Exited
        );
        assert_eq!(
            ExitReason::from_launch_exit(LaunchExit::Code(0), true, vec![]),
            ExitReason::Exited
        );
        assert_eq!(ExitReason::Exited.shell_code(), 0);

        let report = DetectedCrashReport {
            path: "/srv/mc/crash-reports/crash-2026.txt".to_owned(),
            analysis: Ok(CrashReportAnalysis {
                report_type: CrashReportType::Watchdog,
                desc: Some("Watching Server".to_owned()),
                time: None,
            }),
        };
        let crashed_with_zero =
            ExitReason::from_launch_exit(LaunchExit::Code(0), false, vec![report.clone()]);
        assert_eq!(
            crashed_with_zero,
            ExitReason::Crashed {
                code: 0,
                crash_reports: vec![report.clone()],
            }
        );
        assert_eq!(crashed_with_zero.shell_code(), 0);

        let mcpm_unix =
            ExitReason::from_launch_exit(LaunchExit::Signal(ExitReason::SIGKILL), true, vec![]);
        assert_eq!(
            mcpm_unix,
            ExitReason::KilledByKacco {
                exit: LaunchExit::Signal(ExitReason::SIGKILL),
            }
        );
        assert_eq!(mcpm_unix.shell_code(), 137);

        let mcpm_windows = ExitReason::from_launch_exit(LaunchExit::Code(1), true, vec![]);
        assert_eq!(
            mcpm_windows,
            ExitReason::KilledByKacco {
                exit: LaunchExit::Code(1),
            }
        );
        assert_eq!(mcpm_windows.shell_code(), 1);

        let user_kill =
            ExitReason::from_launch_exit(LaunchExit::Signal(ExitReason::SIGKILL), false, vec![]);
        assert_eq!(user_kill, ExitReason::KilledByUser);
        assert_eq!(user_kill.shell_code(), 137);

        let crashed_code =
            ExitReason::from_launch_exit(LaunchExit::Code(37), false, vec![report.clone()]);
        assert_eq!(
            crashed_code,
            ExitReason::Crashed {
                code: 37,
                crash_reports: vec![report],
            }
        );
        assert_eq!(crashed_code.shell_code(), 37);

        let crashed_sigterm = ExitReason::from_launch_exit(LaunchExit::Signal(15), false, vec![]);
        assert_eq!(
            crashed_sigterm,
            ExitReason::Crashed {
                code: 143,
                crash_reports: vec![],
            }
        );
        assert_eq!(crashed_sigterm.shell_code(), 143);

        let crashed_sigsegv_racing_kill =
            ExitReason::from_launch_exit(LaunchExit::Signal(11), true, vec![]);
        assert_eq!(
            crashed_sigsegv_racing_kill,
            ExitReason::Crashed {
                code: 139,
                crash_reports: vec![],
            }
        );
    }
}
