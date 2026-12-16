//! Private shim bootstrap, same-user IPC, instance discovery, and terminal receipts shared
//! across Minecraft Server and Velocity Node runtimes.

use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use kacco_exec::{endpoint::Endpoint, error::ErrorReport};
use kacco_lib::local::managed::{
    journal::WorkspaceLock,
    process::{ArgumentPort, LaunchPlan, RestartDefaultsConfig},
    restart::RestartPolicy,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{operations::shim::*, workspace::HostDomain};

pub(crate) mod cluster_state;
mod events;
mod history;
mod logs;
mod runtime;

const RUNNING_LOCK: &str = "running.lock";

pub(super) fn is_valid_run_id(run_id: &str) -> bool {
    !run_id.is_empty()
        && run_id.len() <= 128
        && run_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Request {
    Inspect(InspectInput),
    FullStatus { run_id: String },
    Command(CommandInput),
    Logs(LogsInput),
    Status(StatusInput),
    Commands(CommandsInput),
    Kill(ControlInput),
    LaunchResult { run_id: String, request_id: String },
}

impl Request {
    fn location(&self) -> Option<(&Path, Option<&str>)> {
        let reference = match self {
            Self::Inspect(input) => {
                return input
                    .server
                    .as_deref()
                    .map(|server| (server, input.run_id.as_deref()));
            }
            Self::Command(input) => &input.reference,
            Self::Logs(input) => &input.reference,
            Self::Status(input) => &input.reference,
            Self::Commands(input) => &input.reference,
            Self::Kill(input) => &input.reference,
            Self::FullStatus { .. } | Self::LaunchResult { .. } => return None,
        };
        Some((&reference.server, Some(&reference.run_id)))
    }

    fn expected_domain(&self) -> Option<HostDomain> {
        match self {
            Self::Inspect(input) => input.expected_domain,
            Self::Command(input) => input.expected_domain,
            Self::Logs(input) => input.expected_domain,
            Self::Status(input) => input.expected_domain,
            Self::Commands(input) => input.expected_domain,
            Self::Kill(input) => input.expected_domain,
            Self::FullStatus { .. } | Self::LaunchResult { .. } => None,
        }
    }

    fn set_server(&mut self, server: PathBuf) {
        match self {
            Self::Inspect(input) => input.server = Some(server),
            Self::Command(input) => input.reference.server = server,
            Self::Logs(input) => input.reference.server = server,
            Self::Status(input) => input.reference.server = server,
            Self::Commands(input) => input.reference.server = server,
            Self::Kill(input) => input.reference.server = server,
            Self::FullStatus { .. } | Self::LaunchResult { .. } => {}
        }
    }

    fn run_id(&self) -> Option<&str> {
        match self {
            Self::Inspect(input) => input.run_id.as_deref(),
            Self::FullStatus { run_id } => Some(run_id),
            Self::Command(input) => Some(&input.reference.run_id),
            Self::Logs(input) => Some(&input.reference.run_id),
            Self::Status(input) => Some(&input.reference.run_id),
            Self::Commands(input) => Some(&input.reference.run_id),
            Self::Kill(input) => Some(&input.reference.run_id),
            Self::LaunchResult { run_id, .. } => Some(run_id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct RunReference {
    run_id: String,
}

#[derive(Serialize, Deserialize)]
struct Record {
    version: u32,
    reference: RunReference,
    key: String,
    launch_request_id: String,
}

/// Domain-typed launch mode handed from Host preparation to `kaccod shim`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "domain", rename_all = "snake_case")]
pub(crate) enum LaunchMode {
    Server { communication: Communication },
    Node,
}

impl LaunchMode {
    pub(crate) const fn profile(self) -> RuntimeProfile {
        match self {
            Self::Server { .. } => RuntimeProfile::MinecraftServer,
            Self::Node => RuntimeProfile::Velocity,
        }
    }
}

/// Host-internal prepared launch payload handed directly to `kaccod shim` via [`Bootstrap`].
///
/// Callers must pass a canonicalized, workspace-validated `server` and a validated `launch_request_id`.
#[derive(Serialize, Deserialize)]
pub(crate) struct PreparedLaunch {
    pub(crate) server: PathBuf,
    pub(crate) mode: LaunchMode,
    pub(crate) plan: LaunchPlan,
    #[serde(default, skip_serializing_if = "RestartPolicy::is_empty")]
    pub(crate) restart: RestartPolicy,
    #[serde(default)]
    pub(crate) argument_port: ArgumentPort,
    pub(crate) launch_request_id: String,
    #[serde(default)]
    pub(crate) run_id: Option<String>,
    #[serde(default)]
    pub(crate) origin: LaunchOrigin,
}

#[derive(Serialize, Deserialize)]
struct Bootstrap {
    launch: PreparedLaunch,
    record: Record,
    #[serde(default)]
    app_name: Option<String>,
    #[serde(default)]
    shim_config: crate::config::ShimConfig,
    #[serde(default)]
    rcon_timeout_ms: Option<u64>,
    #[serde(default)]
    restart_defaults: RestartDefaultsConfig,
}

const RECEIPT_VERSION: u32 = 3;

#[derive(Serialize)]
struct Receipt {
    version: u32,
    snapshot: RunSnapshot,
}

fn legacy_receipt_version() -> u32 {
    1
}

/// Durable exit data deliberately has no server path; the containing folder is its location.
/// `channel` is the single source of truth for the run's [`HostDomain`].
#[derive(Serialize)]
struct RunSnapshot {
    reference: RunReference,
    state: State,
    channel: RuntimeChannel,
    logs: CursorRange,
    origin: LaunchOrigin,
}

#[derive(Deserialize)]
struct ReceiptEnvelope {
    #[serde(default = "legacy_receipt_version")]
    version: u32,
    #[serde(default)]
    profile: Option<RuntimeProfile>,
    snapshot: Value,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireState {
    V3(State),
    V2(LegacyV2State),
    V1(LegacyV1State),
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum LegacyV2State {
    Running {
        server_status: LegacyServerStatus,
        rcon_status: RconStatus,
    },
    Stopping {
        server_status: LegacyServerStatus,
        rcon_status: RconStatus,
    },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LegacyServerStatus {
    StartingOrUnknown,
    GeneratingChunks(u8),
    Done,
    Stopping,
    Exited,
}

impl LegacyServerStatus {
    fn into_server_stage(self) -> ServerStage {
        match self {
            Self::StartingOrUnknown => ServerStage::StartingOrUnknown,
            Self::GeneratingChunks(progress) => ServerStage::GeneratingChunks(progress),
            Self::Done => ServerStage::Done,
            Self::Stopping => ServerStage::Stopping,
            Self::Exited => ServerStage::Exited,
        }
    }

    fn into_node_stage(self) -> NodeStage {
        match self {
            Self::StartingOrUnknown | Self::GeneratingChunks(_) => NodeStage::Starting,
            Self::Done => NodeStage::Done,
            Self::Stopping => NodeStage::Stopping,
            Self::Exited => NodeStage::Exited,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum LegacyV1State {
    Running,
    Stopping,
    Killing,
    Exited,
}

#[derive(Deserialize)]
struct RunSnapshotWire {
    reference: RunReference,
    #[serde(default)]
    profile: Option<RuntimeProfile>,
    state: WireState,
    #[serde(default)]
    exit: Option<ExitReason>,
    #[serde(default)]
    exit_code: Option<u32>,
    #[serde(default)]
    channel: Option<RuntimeChannel>,
    #[serde(default)]
    communication: Option<Communication>,
    #[serde(default)]
    actual_channel: Option<Channel>,
    #[serde(default)]
    logs: Option<CursorRange>,
    #[serde(default)]
    origin: LaunchOrigin,
}

impl RunSnapshotWire {
    fn into_snapshot(
        self,
        version: u32,
        receipt_profile: Option<RuntimeProfile>,
    ) -> Result<RunSnapshot> {
        let channel = if let Some(channel) = self.channel {
            channel
        } else {
            ensure!(
                version < 3,
                "v{version} receipt snapshot missing typed channel"
            );
            let communication = self
                .communication
                .context("legacy receipt snapshot missing communication")?;
            let actual = self
                .actual_channel
                .context("legacy receipt snapshot missing actual_channel")?;
            let profile = match (self.profile, receipt_profile) {
                (Some(RuntimeProfile::Velocity), _) | (_, Some(RuntimeProfile::Velocity)) => {
                    RuntimeProfile::Velocity
                }
                _ => RuntimeProfile::MinecraftServer,
            };
            match profile {
                RuntimeProfile::MinecraftServer => RuntimeChannel::Server {
                    communication,
                    actual,
                },
                RuntimeProfile::Velocity => RuntimeChannel::Node,
            }
        };

        let state = match self.state {
            WireState::V3(state) => state,
            WireState::V2(legacy) => {
                ensure!(version == 2, "legacy v2 state is invalid in v{version} receipt");
                match legacy {
                    LegacyV2State::Running {
                        server_status,
                        rcon_status,
                    } => State::Running {
                        runtime: legacy_runtime_state(channel.domain(), server_status, rcon_status),
                    },
                    LegacyV2State::Stopping {
                        server_status,
                        rcon_status,
                    } => State::Stopping {
                        runtime: legacy_runtime_state(channel.domain(), server_status, rcon_status),
                    },
                }
            }
            WireState::V1(legacy) => {
                ensure!(version == 1, "legacy v1 state is invalid in v{version} receipt");
                match legacy {
                    LegacyV1State::Running => State::Running {
                        runtime: RuntimeState::Server {
                            stage: ServerStage::StartingOrUnknown,
                            rcon: RconStatus::Unknown,
                        },
                    },
                    LegacyV1State::Stopping => State::Stopping {
                        runtime: RuntimeState::Server {
                            stage: ServerStage::Stopping,
                            rcon: RconStatus::Unknown,
                        },
                    },
                    LegacyV1State::Killing => State::Killing,
                    LegacyV1State::Exited => State::Exited {
                        reason: self
                            .exit
                            .or_else(|| self.exit_code.map(ExitReason::from_legacy_code))
                            .unwrap_or(ExitReason::Exited),
                    },
                }
            }
        };

        if let Some(runtime) = state.runtime() {
            ensure!(
                runtime.domain() == channel.domain(),
                "receipt state domain ({}) conflicts with channel domain ({})",
                runtime.domain(),
                channel.domain()
            );
        }

        Ok(RunSnapshot {
            reference: self.reference,
            state,
            channel,
            logs: self.logs.unwrap_or(CursorRange {
                oldest: 0,
                latest: 0,
            }),
            origin: self.origin,
        })
    }
}

fn legacy_runtime_state(
    domain: HostDomain,
    server_status: LegacyServerStatus,
    rcon_status: RconStatus,
) -> RuntimeState {
    match domain {
        HostDomain::Server => RuntimeState::Server {
            stage: server_status.into_server_stage(),
            rcon: rcon_status,
        },
        HostDomain::Node => RuntimeState::Node {
            stage: server_status.into_node_stage(),
        },
    }
}

impl From<Snapshot> for RunSnapshot {
    fn from(value: Snapshot) -> Self {
        Self {
            reference: RunReference {
                run_id: value.reference.run_id,
            },
            state: value.state,
            channel: value.channel,
            logs: value.logs,
            origin: value.origin,
        }
    }
}

impl From<RunSnapshot> for Snapshot {
    fn from(value: RunSnapshot) -> Self {
        Self {
            reference: ShimRef {
                server: PathBuf::new(),
                run_id: value.reference.run_id,
            },
            state: value.state,
            channel: value.channel,
            logs: value.logs,
            origin: value.origin,
        }
    }
}

/// Invoked only by the thin `kaccod shim` entry. Bootstrap never appears on argv or disk.
pub async fn serve() -> Result<()> {
    let mut input = tokio::io::stdin();
    let bootstrap: Bootstrap = read_frame(&mut input)
        .await
        .context("failed to receive shim bootstrap")?;
    drop(input);
    let result = runtime::start(bootstrap).await;
    if let Err(error) = &result {
        let reply: std::result::Result<Launched, ErrorReport> = Err(ErrorReport::capture(error));
        let _ = write_frame(&mut tokio::io::stdout(), &reply).await;
    }
    result
}

/// Best-effort read-only check whether a managed shim currently holds `running.lock` for `server`.
/// Never creates directories, performs IPC, or fails the caller.
pub(crate) fn is_running_best_effort(server: &Path) -> bool {
    let Ok(directory) = existing_run_directory(server) else {
        return false;
    };
    let Some(directory) = directory else {
        return false;
    };
    is_running(&directory).unwrap_or(false)
}

/// Verifies that no active or unmanaged shim is present without creating `<meta_dir>/run`
/// or writing any files.
pub(crate) fn ensure_inactive_readonly(server: &Path) -> Result<()> {
    let server = std::fs::canonicalize(server).context("failed to resolve workspace root")?;
    if let Some(directory) = existing_run_directory(&server)? {
        ensure_inactive_in_directory(&directory)?;
    }
    Ok(())
}

fn existing_run_directory(server: &Path) -> Result<Option<PathBuf>> {
    let directory = run_dir_path(server);
    let metadata = match std::fs::symlink_metadata(&directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).context("failed to inspect shim run directory"),
    };
    ensure!(
        metadata.is_dir() && !metadata.file_type().is_symlink(),
        "shim run directory must be a directory and not a symlink"
    );
    Ok(Some(directory))
}

/// Acquires a shared or exclusive OS lock on `<meta_dir>/run/running.lock` for lock debugging.
/// Does not create `<meta_dir>/run` when acquiring a shared lock if missing; creates on exclusive.
pub(crate) fn acquire_running_lock(server: &Path, exclusive: bool) -> Result<(File, PathBuf)> {
    let server = std::fs::canonicalize(server).context("failed to resolve workspace root")?;
    if exclusive {
        let directory = run_directory(&server)?;
        let path = directory.join(RUNNING_LOCK);
        let file = lock(&path)?;
        return Ok((file, path));
    }
    let run_dir = run_dir_path(&server);
    match std::fs::symlink_metadata(&run_dir) {
        Ok(metadata) => ensure!(
            metadata.is_dir() && !metadata.file_type().is_symlink(),
            "shim run directory must be a directory and not a symlink"
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            bail!(
                "running lock file does not exist: {:?}",
                run_dir.join(RUNNING_LOCK)
            );
        }
        Err(error) => return Err(error).context("failed to inspect shim run directory"),
    }
    let path = run_dir.join(RUNNING_LOCK);
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) => ensure!(
            metadata.is_file(),
            "running lock path is not a regular file: {path:?}"
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            bail!("running lock file does not exist: {path:?}");
        }
        Err(error) => return Err(error).context("failed to inspect running lock"),
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options
        .open(&path)
        .with_context(|| format!("failed to open running lock {path:?}"))?;
    file.try_lock_shared()
        .context("shim is already running or cannot be locked")?;
    Ok((file, path))
}

fn read_receipt(directory: &Path) -> Result<Option<Receipt>> {
    let Some(envelope) = read_optional::<ReceiptEnvelope>(&directory.join("finished.json"))? else {
        return Ok(None);
    };
    ensure!(
        matches!(envelope.version, 1..=RECEIPT_VERSION),
        "unsupported finished receipt version {}",
        envelope.version
    );
    let wire: RunSnapshotWire =
        serde_json::from_value(envelope.snapshot).context("invalid finished receipt snapshot")?;
    let snapshot = wire.into_snapshot(envelope.version, envelope.profile)?;
    Ok(Some(Receipt {
        version: envelope.version,
        snapshot,
    }))
}

fn ensure_inactive_in_directory(directory: &Path) -> Result<()> {
    if is_running(directory)? {
        bail!("workspace process is currently running; stop it before modifying the workspace");
    }
    let Some(record) = read_optional::<Record>(&directory.join("instance.json"))? else {
        return Ok(());
    };
    ensure!(record.version == 1, "unsupported shim discovery version");
    let finished = read_receipt(directory)?.is_some_and(|receipt| {
        receipt.snapshot.reference == record.reference && receipt.snapshot.state.is_exited()
    });
    if finished {
        return Ok(());
    }
    bail!("shim is unmanaged or this is a copied running record; Java's exit was not confirmed");
}

/// Non-creating, non-blocking liveness probe against `<meta_dir>/run/running.lock`.
fn is_running(directory: &Path) -> Result<bool> {
    let path = directory.join(RUNNING_LOCK);
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) => ensure!(
            metadata.is_file(),
            "running lock path is not a regular file: {path:?}"
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error).context("failed to inspect running lock"),
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = match options.open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error).context("failed to inspect running lock"),
    };
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            Ok(false)
        }
        Err(std::fs::TryLockError::WouldBlock) => Ok(true),
        Err(std::fs::TryLockError::Error(error)) => {
            Err(error).context("failed to inspect running lock")
        }
    }
}

/// Spawns an independent `kaccod shim` for a validated [`PreparedLaunch`] under the shared
/// [`WorkspaceLock`].
///
/// Expects `prepared.server` to be canonicalized and workspace-validated, and `prepared.launch_request_id`
/// to be validated by the calling operation.
pub(crate) async fn spawn_prepared(
    prepared: PreparedLaunch,
    backend_config: &crate::config::BackendConfig,
) -> Result<Launched> {
    let profile = prepared.mode.profile();
    let workspace_lock = WorkspaceLock::acquire_write(&prepared.server)
        .context("workspace is busy or another launch is being prepared")?;
    let directory = run_directory(&prepared.server)?;
    if let Some(record) = read_optional::<Record>(&directory.join("instance.json"))? {
        ensure!(record.version == 1, "unsupported shim discovery version");
        // A matching receipt proves this run ended, even after the folder was moved.
        // Never send a stale record to an endpoint now owned by another workspace.
        let finished = read_receipt(&directory)?.filter(|receipt| {
            receipt.snapshot.reference == record.reference && receipt.snapshot.state.is_exited()
        });
        publish(&directory.join("instance.json"), &record)?;
        if let Some(receipt) = finished {
            publish(&directory.join("finished.json"), &receipt)?;
            match std::fs::remove_file(run_hint_path(&record.reference.run_id)?) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error).context("failed to remove completed run hint"),
            }
            ensure!(
                record.launch_request_id != prepared.launch_request_id,
                "this launch request already exited; a new request id is required"
            );
        } else {
            ensure!(
                is_running(&directory)?,
                "shim is unmanaged or this is a copied running record; Java's exit was not confirmed"
            );
            publish(&run_hint_path(&record.reference.run_id)?, &record)?;
            let mut launched: Launched = serde_json::from_value(
                request(
                    &record,
                    &Request::LaunchResult {
                        run_id: record.reference.run_id.clone(),
                        request_id: prepared.launch_request_id.clone(),
                    },
                )
                .await?,
            )
            .context("invalid existing launch result")?;
            launched.reference.server = prepared.server;
            return Ok(launched);
        }
    }
    ensure!(
        !is_running(&directory)?,
        "shim is already running or its running lock is held"
    );
    let current_revision = match profile {
        RuntimeProfile::MinecraftServer => {
            kacco_lib::local::mc::server::config::read_revision_locked(
                &prepared.server,
                &workspace_lock,
            )
        }
        RuntimeProfile::Velocity => kacco_lib::local::node::config::read_revision_locked(
            &prepared.server,
            &workspace_lock,
        ),
    }
    .context("cannot launch while configuration is unavailable or has an unfinished publication")?;
    ensure!(
        current_revision == *prepared.plan.revision(),
        "configuration changed during launch preparation; retry launching"
    );
    let run_id = match &prepared.run_id {
        Some(id) => {
            ensure!(is_valid_run_id(id), "invalid run id");
            id.clone()
        }
        None => uuid::Uuid::new_v4().to_string(),
    };
    cluster_state::remove_stale(&directory, &run_id)?;
    let mut hash = blake3::Hasher::new();
    hash.update(b"mcpm.server.shim\0");
    hash.update(prepared.server.as_os_str().as_encoded_bytes());
    let key = hash.finalize().to_hex()[..16].to_string();
    let record = Record {
        version: 1,
        reference: RunReference { run_id },
        key,
        launch_request_id: prepared.launch_request_id.clone(),
    };
    let rcon_timeout_ms = match profile {
        RuntimeProfile::MinecraftServer => {
            u64::try_from(backend_config.server.rcon.timeout.as_millis())
                .ok()
                .filter(|&ms| ms > 0)
        }
        RuntimeProfile::Velocity => None,
    };
    let bootstrap = Bootstrap {
        launch: prepared,
        record,
        app_name: Some(kacco_lib::config::layout::current().app_name().to_owned()),
        shim_config: backend_config.shim,
        rcon_timeout_ms,
        restart_defaults: backend_config.server.restart.clone(),
    };
    let executable = match &backend_config.daemon_executable {
        Some(path) => path.clone(),
        None => kacco_exec::daemon::executable()?,
    };
    let diagnostic = private_file(&directory.join("shim.log"))?;
    let mut command = tokio::process::Command::new(&executable);
    command
        .arg("shim")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(diagnostic);
    detach(&mut command);
    let mut child = command
        .spawn()
        .with_context(|| format!("failed to start shim host {executable:?}"))?;
    let result = async {
        let mut stdin = child.stdin.take().context("missing shim bootstrap pipe")?;
        write_frame(&mut stdin, &bootstrap).await?;
        stdin.shutdown().await?;
        drop(stdin);
        let mut stdout = child.stdout.take().context("missing shim readiness pipe")?;
        let reply: std::result::Result<Launched, ErrorReport> = tokio::time::timeout(
            backend_config.shim.timeouts.launch_ready,
            read_frame(&mut stdout),
        )
        .await
        .context("shim did not acknowledge Java spawn; its state is unknown")??;
        reply.map_err(ErrorReport::into_error)
    }
    .await;
    // Tokio's child handle does not kill on drop. Reap the independent shim when possible.
    tokio::spawn(async move {
        let _ = child.wait().await;
    });
    result.map(|mut launched| {
        launched.reference.server = bootstrap.launch.server;
        launched
    })
}

fn run_hint_path(run_id: &str) -> Result<PathBuf> {
    ensure!(!run_id.is_empty() && run_id.len() <= 128, "invalid run id");
    let mut hash = blake3::Hasher::new();
    hash.update(b"mcpm.server.shim.run\0");
    hash.update(run_id.as_bytes());
    let key = hash.finalize().to_hex();
    // Not a link state .json: link discovery must not interpret shim hints.
    Ok(Endpoint::for_key(&key[..16])?
        .state_path()
        .with_extension("shim"))
}

/// Exclusive live-run discovery hint; neither its content nor its name contains a workspace path.
struct RunHint {
    path: PathBuf,
}

impl RunHint {
    fn create(record: &Record) -> Result<Self> {
        let path = run_hint_path(&record.reference.run_id)?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        let mut file = options
            .open(&path)
            .context("RunHintCollision: run lookup address is already occupied; refusing launch")?;
        let hint = Self { path };
        serde_json::to_writer(&mut file, record)?;
        file.flush()?;
        Ok(hint)
    }
}

impl Drop for RunHint {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub(crate) async fn full_status(input: FullStatusInput) -> Result<FullStatusOutput> {
    let server =
        std::fs::canonicalize(&input.server).context("failed to resolve workspace root")?;
    let domain = crate::workspace::resolve_host_domain(&server, input.expected_domain)?;
    crate::workspace::require_current_for_domain(&server, domain)?;
    let Some(directory) = existing_run_directory(&server)? else {
        return Ok(FullStatusOutput::NoManagedRun { server, domain });
    };
    let Some(record) = read_optional::<Record>(&directory.join("instance.json"))? else {
        ensure!(
            !is_running(&directory)?,
            "running lock is held but there is no shim instance record"
        );
        return Ok(FullStatusOutput::NoManagedRun { server, domain });
    };
    ensure!(record.version == 1, "unsupported shim discovery version");

    let receipt = || {
        Ok::<_, anyhow::Error>(terminal_status(&record, Some(&server))?.map(|snapshot| {
            FullStatusOutput::Managed(FullStatusSnapshot {
                snapshot,
                live: None,
            })
        }))
    };
    if let Some(finished) = receipt()? {
        return Ok(finished);
    }

    let error = if is_running(&directory)? {
        match request(
            &record,
            &Request::FullStatus {
                run_id: record.reference.run_id.clone(),
            },
        )
        .await
        {
            Ok(value) => {
                let mut status: FullStatusSnapshot =
                    serde_json::from_value(value).context("invalid shim full status response")?;
                status.snapshot.reference.server = server;
                return Ok(FullStatusOutput::Managed(status));
            }
            Err(error) if error.is::<Rejected>() => return Err(error),
            Err(error) => error.context("shim unreachable; Java may still be running (unmanaged)"),
        }
    } else {
        anyhow::anyhow!(
            "shim is unmanaged or this is a copied running record; Java's exit was not confirmed"
        )
    };

    // The shim may publish its receipt and drop the endpoint or lock after discovery.
    match receipt() {
        Ok(Some(finished)) => Ok(finished),
        Ok(None) => Err(error),
        Err(receipt_error) => {
            Err(error.context(format!("failed to recheck exit receipt: {receipt_error:#}")))
        }
    }
}

pub(crate) async fn call<T: DeserializeOwned>(
    mut request_input: Request,
) -> Result<(T, Option<PathBuf>)> {
    let (record, server) = locate(&mut request_input)?;
    if let Some(server) = &server {
        let directory = run_dir_path(server);
        if let Some(receipt) = read_receipt(&directory)?
            && receipt.snapshot.reference == record.reference
            && receipt.snapshot.state.is_exited()
        {
            return Ok((
                serde_json::from_value(receipt.reply(request_input)?)?,
                Some(server.clone()),
            ));
        }
        ensure!(
            is_running(&directory)?,
            "shim is unmanaged or this is a copied running record; Java's exit was not confirmed"
        );
    }
    match request(&record, &request_input).await {
        Ok(value) => Ok((
            serde_json::from_value(value).context("invalid shim response")?,
            server,
        )),
        Err(error) => {
            if error.is::<Rejected>() {
                return Err(error);
            }
            if let Some(server) = &server
                && let Some(receipt) = read_receipt(&run_dir_path(server))?
                && receipt.snapshot.reference == record.reference
                && receipt.snapshot.state.is_exited()
            {
                return Ok((
                    serde_json::from_value(receipt.reply(request_input)?)?,
                    Some(server.clone()),
                ));
            }
            Err(error).context("shim unreachable; Java may still be running (unmanaged)")
        }
    }
}

fn locate(request_input: &mut Request) -> Result<(Record, Option<PathBuf>)> {
    let server = request_input
        .location()
        .map(|(server, _)| server)
        .filter(|server| !server.as_os_str().is_empty())
        .map(std::fs::canonicalize)
        .transpose()
        .context("failed to resolve workspace root")?;
    if let Some(server) = &server {
        let domain =
            crate::workspace::resolve_host_domain(server, request_input.expected_domain())?;
        crate::workspace::require_current_for_domain(server, domain)?;
        if let Request::Command(input) = request_input
            && input.require_rcon
            && domain == HostDomain::Node
        {
            bail!("RCON is not supported for Velocity Node workspaces");
        }
    }
    let record: Record = if let Some(server) = &server {
        read_optional(&run_dir_path(server).join("instance.json"))?
            .context("no shim instance; launch the workspace first")?
    } else {
        let run_id = request_input
            .run_id()
            .context("operation requires workspace path or run_id")?;
        read_optional(&run_hint_path(run_id)?)?.context("shim run id was not found")?
    };
    ensure!(record.version == 1, "unsupported shim discovery version");
    ensure!(
        request_input
            .run_id()
            .is_none_or(|id| id == record.reference.run_id),
        "run id no longer identifies this workspace instance"
    );
    if let Request::Inspect(input) = request_input {
        input.run_id = Some(record.reference.run_id.clone());
    }
    if let Some(server) = &server {
        request_input.set_server(server.clone());
    }
    Ok((record, server))
}

pub(crate) async fn subscribe_logs(
    input: LogsInput,
    shim_config: crate::config::ShimConfig,
    sender: kacco_exec::operation::StreamSender<LogBatch>,
) -> Result<()> {
    let mut request_input = Request::Logs(input);
    let (record, server) = locate(&mut request_input)?;
    if let Some(server) = &server {
        if let Some(receipt) = read_receipt(&run_dir_path(server))?
            && receipt.snapshot.reference == record.reference
            && receipt.snapshot.state.is_exited()
        {
            let Request::Logs(input) = request_input else {
                unreachable!()
            };
            return retained_logs(
                receipt,
                &run_dir_path(server),
                input,
                shim_config,
                sender,
            )
            .await;
        }
        ensure!(
            is_running(&run_dir_path(server))?,
            "shim is unmanaged or this is a copied running record; Java's exit was not confirmed"
        );
    }
    let endpoint = Endpoint::for_key(&record.key)?;
    let connection = tokio::time::timeout(shim_config.timeouts.connect, endpoint.connect())
        .await
        .context("shim log channel connection timed out")?;
    let (mut reader, mut writer) = match connection {
        Ok(connection) => connection,
        Err(error) => {
            if let Some(server) = &server
                && let Some(receipt) = read_receipt(&run_dir_path(server))?
                && receipt.snapshot.reference == record.reference
                && receipt.snapshot.state.is_exited()
            {
                let Request::Logs(input) = request_input else {
                    unreachable!()
                };
                return retained_logs(
                    receipt,
                    &run_dir_path(server),
                    input,
                    shim_config,
                    sender,
                )
                .await;
            }
            return Err(error).context("shim log channel unreachable; Java may still be running");
        }
    };
    write_frame(&mut writer, &request_input).await?;
    loop {
        let reply: std::result::Result<LogBatch, ErrorReport> = read_frame(&mut reader)
            .await
            .context("log channel closed before the source finished")?;
        let batch = reply.map_err(ErrorReport::into_error)?;
        let finished = batch.finished;
        sender.send(batch).await?;
        if finished {
            return Ok(());
        }
    }
}

pub(crate) async fn subscribe_status(
    input: StatusInput,
    shim_config: crate::config::ShimConfig,
    sender: kacco_exec::operation::StreamSender<Snapshot>,
) -> Result<()> {
    let mut subscription = StatusSubscription::connect(input, shim_config).await?;
    while let Some(snapshot) = subscription.next().await? {
        sender.send(snapshot).await?;
    }
    Ok(())
}

/// Event-driven status stream over a live shim IPC channel or terminal `finished.json` receipt.
pub(crate) struct StatusSubscription(StatusSubscriptionInner);

enum StatusSubscriptionInner {
    Immediate(Option<Snapshot>),
    Live {
        record: Record,
        server: Option<PathBuf>,
        timeout: Duration,
        reader: Box<dyn AsyncRead + Unpin + Send>,
        _writer: Box<dyn AsyncWrite + Unpin + Send>,
        finished: bool,
    },
}

impl StatusSubscription {
    pub(crate) async fn connect(
        mut input: StatusInput,
        shim_config: crate::config::ShimConfig,
    ) -> Result<Self> {
        let default_interval_ms = shim_config.runtime.default_status_interval_ms();
        input.interval_ms.get_or_insert(default_interval_ms);
        let timeout = input.timeout_with_default(default_interval_ms);
        let mut request_input = Request::Status(input);
        let (record, server) = locate(&mut request_input)?;
        if let Some(snapshot) = terminal_status(&record, server.as_deref())? {
            return Ok(Self(StatusSubscriptionInner::Immediate(Some(snapshot))));
        }
        if let Some(server) = &server
            && !is_running(&run_dir_path(server))?
        {
            if let Some(snapshot) = terminal_status(&record, Some(server))? {
                return Ok(Self(StatusSubscriptionInner::Immediate(Some(snapshot))));
            }
            bail!(
                "shim is unmanaged or this is a copied running record; Java's exit was not confirmed"
            );
        }
        let endpoint = Endpoint::for_key(&record.key)?;
        let connection = tokio::time::timeout(shim_config.timeouts.connect, endpoint.connect())
            .await
            .context("state Channel connection timed out")?;
        let (reader, mut writer) = match connection {
            Ok(connection) => connection,
            Err(error) => {
                let error = error.context("state Channel unreachable; Java may still be running");
                return match terminal_status(&record, server.as_deref()) {
                    Ok(Some(snapshot)) => {
                        Ok(Self(StatusSubscriptionInner::Immediate(Some(snapshot))))
                    }
                    Ok(None) => Err(error),
                    Err(receipt_error) => Err(error.context(format!(
                        "failed to recheck exit receipt: {receipt_error:#}"
                    ))),
                };
            }
        };
        if let Err(error) = write_frame(&mut writer, &request_input).await {
            return match terminal_status(&record, server.as_deref()) {
                Ok(Some(snapshot)) => Ok(Self(StatusSubscriptionInner::Immediate(Some(snapshot)))),
                Ok(None) => Err(error),
                Err(receipt_error) => Err(error.context(format!(
                    "failed to recheck exit receipt: {receipt_error:#}"
                ))),
            };
        }
        Ok(Self(StatusSubscriptionInner::Live {
            record,
            server,
            timeout,
            reader: Box::new(reader),
            _writer: Box::new(writer),
            finished: false,
        }))
    }

    pub(crate) async fn next(&mut self) -> Result<Option<Snapshot>> {
        match &mut self.0 {
            StatusSubscriptionInner::Immediate(slot) => Ok(slot.take()),
            StatusSubscriptionInner::Live {
                record,
                server,
                timeout,
                reader,
                finished,
                ..
            } => {
                if *finished {
                    return Ok(None);
                }
                let frame = tokio::time::timeout(*timeout, read_frame(reader))
                    .await
                    .context("state Channel heartbeat timed out; Java's exit is not confirmed")?;
                let reply: std::result::Result<Snapshot, ErrorReport> = match frame {
                    Ok(reply) => reply,
                    Err(error) => {
                        let error = error.context(
                            "state Channel disconnected before a final Java exit snapshot",
                        );
                        return match terminal_status(record, server.as_deref()) {
                            Ok(Some(snapshot)) => {
                                *finished = true;
                                Ok(Some(snapshot))
                            }
                            Ok(None) => Err(error),
                            Err(receipt_error) => Err(error.context(format!(
                                "failed to recheck exit receipt: {receipt_error:#}"
                            ))),
                        };
                    }
                };
                let mut snapshot = reply.map_err(ErrorReport::into_error)?;
                if let Some(server) = server {
                    snapshot.reference.server = server.clone();
                }
                if snapshot.state.is_exited() {
                    *finished = true;
                }
                Ok(Some(snapshot))
            }
        }
    }
}

/// Forwards a live-only subscription; Ready is sent only after the shim registered its cursor.
pub(crate) async fn subscribe_commands(
    input: CommandsInput,
    shim_config: crate::config::ShimConfig,
    sender: kacco_exec::operation::StreamSender<CommandEvent>,
) -> Result<()> {
    let mut request_input = Request::Commands(input);
    let (record, server) = locate(&mut request_input)?;
    if terminal_status(&record, server.as_deref())?.is_some() {
        sender.send(CommandEvent::Ready).await?;
        sender.send(CommandEvent::Done).await?;
        return Ok(());
    }
    if let Some(server) = &server {
        ensure!(
            is_running(&run_dir_path(server))?,
            "command results require the original managed instance"
        );
    }
    let endpoint = Endpoint::for_key(&record.key)?;
    let (mut reader, mut writer) =
        tokio::time::timeout(shim_config.timeouts.connect, endpoint.connect())
            .await
            .context("command result Channel connection timed out")??;
    write_frame(&mut writer, &request_input).await?;
    loop {
        let reply: std::result::Result<CommandEvent, ErrorReport> =
            read_frame(&mut reader)
                .await
                .context("command result Channel disconnected before completion")?;
        let event = reply.map_err(ErrorReport::into_error)?;
        let done = matches!(event, CommandEvent::Done);
        sender.send(event).await?;
        if done {
            return Ok(());
        }
    }
}

fn terminal_status(record: &Record, server: Option<&Path>) -> Result<Option<Snapshot>> {
    let Some(server) = server else {
        return Ok(None);
    };
    let Some(receipt) = read_receipt(&run_dir_path(server))? else {
        return Ok(None);
    };
    if receipt.snapshot.reference != record.reference || !receipt.snapshot.state.is_exited() {
        return Ok(None);
    }
    let mut snapshot = Snapshot::from(receipt.snapshot);
    snapshot.reference.server = server.to_owned();
    Ok(Some(snapshot))
}

async fn retained_logs(
    receipt: Receipt,
    directory: &Path,
    mut input: LogsInput,
    shim_config: crate::config::ShimConfig,
    sender: kacco_exec::operation::StreamSender<LogBatch>,
) -> Result<()> {
    if receipt.version == 1 {
        sender
            .send(LogBatch {
                batch: Vec::new(),
                next_cursor: 0,
                gap: None,
                finished: true,
            })
            .await?;
        return Ok(());
    }
    ensure!(
        matches!(receipt.version, 2..=RECEIPT_VERSION),
        "unsupported finished receipt version {}",
        receipt.version
    );
    let log_capacity = shim_config.limits.log_capacity_per_source();
    let buffer = logs::Buffer::restore_with_capacity(
        directory,
        &receipt.snapshot.reference.run_id,
        &receipt.snapshot.logs,
        log_capacity,
    )?;
    loop {
        let batch = buffer.read(&input)?;
        input.cursor = Some(batch.next_cursor);
        let finished = batch.finished;
        sender.send(batch).await?;
        if finished {
            return Ok(());
        }
    }
}

impl Receipt {
    fn reply(self, request: Request) -> Result<Value> {
        match request {
            Request::Inspect(_) => Ok(serde_json::to_value(Snapshot::from(self.snapshot))?),
            Request::Kill(_) => Ok(serde_json::to_value(KillResult::AlreadyExited)?),
            Request::Command(_) => Ok(serde_json::to_value(CommandResult {
                status: CommandStatus::Exited,
                channel: self.snapshot.channel.actual_channel(),
                output: None,
                result: CommandOutcome::Unknown,
                diagnostic: Some("Java has exited".into()),
            })?),
            _ => bail!("Java has exited"),
        }
    }
}

async fn request(record: &Record, input: &Request) -> Result<Value> {
    let shim_config = crate::config::current().shim;
    let endpoint = Endpoint::for_key(&record.key)?;
    let (mut reader, mut writer) =
        tokio::time::timeout(shim_config.timeouts.connect, endpoint.connect())
            .await
            .context("shim connection timed out")??;
    write_frame(&mut writer, input).await?;
    let reply: std::result::Result<Value, ErrorReport> =
        tokio::time::timeout(shim_config.timeouts.request, read_frame(&mut reader))
            .await
            .with_context(|| match input {
                Request::FullStatus { .. } => "shim full status request timed out",
                _ => "shim request timed out; command outcome may be unknown",
            })??;
    reply.map_err(|report| Rejected(report.into_error()).into())
}

#[derive(Debug, thiserror::Error)]
#[error("shim rejected operation")]
struct Rejected(#[source] anyhow::Error);

async fn read_frame<R: AsyncRead + Unpin, T: DeserializeOwned>(reader: &mut R) -> Result<T> {
    let length = reader.read_u32().await? as usize;
    ensure!(length <= 32 * 1024 * 1024, "shim frame exceeds limit");
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).await?;
    serde_json::from_slice(&bytes).context("invalid shim frame")
}

async fn write_frame<W: AsyncWrite + Unpin, T: Serialize>(writer: &mut W, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    ensure!(bytes.len() <= 32 * 1024 * 1024, "shim frame exceeds limit");
    writer.write_u32(bytes.len() as u32).await?;
    writer.write_all(&bytes).await?;
    writer.flush().await?;
    Ok(())
}

fn run_dir_path(server: &Path) -> PathBuf {
    kacco_lib::config::layout::current().meta_path(server, "run")
}

fn run_directory(server: &Path) -> Result<PathBuf> {
    let path = run_dir_path(server);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&path)?;
        use std::os::unix::fs::MetadataExt;
        let metadata = std::fs::symlink_metadata(&path)?;
        ensure!(
            metadata.is_dir()
                && !metadata.file_type().is_symlink()
                && metadata.uid() == unsafe { libc::geteuid() }
                && metadata.mode() & 0o077 == 0,
            "shim run directory must be private, owned by the current user and not a symlink"
        );
    }
    #[cfg(windows)]
    std::fs::create_dir_all(&path)?;
    Ok(path)
}

fn private_file(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    options
        .open(path)
        .with_context(|| format!("failed to open shim file {path:?}"))
}

fn lock(path: &Path) -> Result<File> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => ensure!(
            metadata.is_file(),
            "running lock path is not a regular file: {path:?}"
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("failed to inspect running lock"),
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(path)?;
    file.try_lock()
        .context("shim is already running or launching")?;
    Ok(file)
}

fn read_optional<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match File::open(path) {
        Ok(file) => Ok(Some(
            serde_json::from_reader(file).with_context(|| format!("invalid shim data {path:?}"))?,
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("failed to read shim data {path:?}")),
    }
}

fn publish<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let mut temporary =
        tempfile::NamedTempFile::new_in(path.parent().context("missing shim data parent")?)?;
    serde_json::to_writer(&mut temporary, value)?;
    temporary.flush()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn detach(command: &mut tokio::process::Command) {
    #[cfg(unix)]
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};
        command.creation_flags(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipts_support_v1_v2_compatibility_v3_round_trip_and_reject_future_versions() {
        let dir = tempfile::tempdir().unwrap();
        let finished = dir.path().join("finished.json");

        // Legacy v1 receipt: omitted version, omitted profile, legacy string state + exit_code.
        let legacy_v1 = r#"{
            "snapshot": {
                "reference": { "run_id": "00000000-0000-0000-0000-000000000001" },
                "state": "exited",
                "exit_code": 1,
                "communication": "auto",
                "actual_channel": "stdin",
                "stdout": { "oldest": 0, "latest": 128 },
                "stderr": { "oldest": 0, "latest": 32 }
            }
        }"#;
        std::fs::write(&finished, legacy_v1).unwrap();
        let receipt = read_receipt(dir.path()).unwrap().unwrap();
        assert_eq!(receipt.version, 1);
        assert_eq!(
            receipt.snapshot.channel,
            RuntimeChannel::Server {
                communication: Communication::Auto,
                actual: Channel::Stdin,
            }
        );
        assert_eq!(
            receipt.snapshot.state,
            State::Exited {
                reason: ExitReason::Crashed {
                    code: 1,
                    crash_reports: Vec::new(),
                },
            }
        );
        assert_eq!(
            (receipt.snapshot.logs.oldest, receipt.snapshot.logs.latest),
            (0, 0)
        );
        assert_eq!(receipt.snapshot.origin, LaunchOrigin::Direct);
        assert_eq!(Snapshot::from(receipt.snapshot).domain(), HostDomain::Server);

        // Legacy v2 receipt without `profile` defaults to Server and converts legacy state.
        let legacy_v2_server = r#"{
            "version": 2,
            "snapshot": {
                "reference": { "run_id": "00000000-0000-0000-0000-000000000002" },
                "state": { "kind": "running", "server_status": "done", "rcon_status": "connected" },
                "communication": "auto",
                "actual_channel": "rcon",
                "logs": { "oldest": 0, "latest": 16 }
            }
        }"#;
        std::fs::write(&finished, legacy_v2_server).unwrap();
        let receipt = read_receipt(dir.path()).unwrap().unwrap();
        assert_eq!(receipt.version, 2);
        assert_eq!(
            receipt.snapshot.channel,
            RuntimeChannel::Server {
                communication: Communication::Auto,
                actual: Channel::Rcon,
            }
        );
        assert_eq!(
            receipt.snapshot.state,
            State::Running {
                runtime: RuntimeState::Server {
                    stage: ServerStage::Done,
                    rcon: RconStatus::Connected,
                },
            }
        );

        // Legacy v2 Velocity receipt converts cleanly to Node channel and NodeStage.
        let legacy_v2_velocity = r#"{
            "version": 2,
            "profile": "velocity",
            "snapshot": {
                "reference": { "run_id": "00000000-0000-0000-0000-000000000003" },
                "state": { "kind": "stopping", "server_status": "stopping", "rcon_status": "unavailable" },
                "communication": "stdin",
                "actual_channel": "stdin",
                "logs": { "oldest": 0, "latest": 42 }
            }
        }"#;
        std::fs::write(&finished, legacy_v2_velocity).unwrap();
        let receipt = read_receipt(dir.path()).unwrap().unwrap();
        assert_eq!(receipt.version, 2);
        assert_eq!(receipt.snapshot.channel, RuntimeChannel::Node);
        assert_eq!(
            receipt.snapshot.state,
            State::Stopping {
                runtime: RuntimeState::Node {
                    stage: NodeStage::Stopping,
                },
            }
        );
        assert_eq!(receipt.snapshot.origin, LaunchOrigin::Direct);
        assert_eq!(Snapshot::from(receipt.snapshot).domain(), HostDomain::Node);

        // Legacy v3 receipt written before `origin` existed defaults to Direct.
        let legacy_v3_no_origin = r#"{
            "version": 3,
            "snapshot": {
                "reference": { "run_id": "00000000-0000-0000-0000-000000000006" },
                "state": { "kind": "exited", "reason": { "kind": "exited" } },
                "channel": { "domain": "node" },
                "logs": { "oldest": 0, "latest": 12 }
            }
        }"#;
        std::fs::write(&finished, legacy_v3_no_origin).unwrap();
        let decoded = read_receipt(dir.path()).unwrap().unwrap();
        assert_eq!(decoded.version, 3);
        assert_eq!(decoded.snapshot.origin, LaunchOrigin::Direct);

        // v3 Server receipt round-trips without redundant profile fields and preserves Cluster origin.
        let cluster_origin = LaunchOrigin::Cluster {
            parent: PathBuf::from("/srv/network/proxy"),
            parent_run_id: Some("parent-run-42".into()),
            route: "survival".into(),
        };
        let v3_server = Receipt {
            version: RECEIPT_VERSION,
            snapshot: RunSnapshot {
                reference: RunReference {
                    run_id: "00000000-0000-0000-0000-000000000004".into(),
                },
                state: State::Exited {
                    reason: ExitReason::Exited,
                },
                channel: RuntimeChannel::Server {
                    communication: Communication::Rcon,
                    actual: Channel::Rcon,
                },
                logs: CursorRange {
                    oldest: 0,
                    latest: 24,
                },
                origin: cluster_origin.clone(),
            },
        };
        publish(&finished, &v3_server).unwrap();
        let raw: Value = serde_json::from_slice(&std::fs::read(&finished).unwrap()).unwrap();
        assert!(raw.get("profile").is_none());
        assert!(raw["snapshot"].get("profile").is_none());
        let decoded = read_receipt(dir.path()).unwrap().unwrap();
        assert_eq!(decoded.version, 3);
        assert_eq!(
            decoded.snapshot.channel,
            RuntimeChannel::Server {
                communication: Communication::Rcon,
                actual: Channel::Rcon,
            }
        );
        assert_eq!(decoded.snapshot.origin, cluster_origin);
        let full = Snapshot::from(decoded.snapshot);
        assert_eq!(full.domain(), HostDomain::Server);
        assert_eq!(full.origin, cluster_origin);

        // v3 Node receipt round-trips cleanly.
        let v3_node = Receipt {
            version: RECEIPT_VERSION,
            snapshot: RunSnapshot {
                reference: RunReference {
                    run_id: "00000000-0000-0000-0000-000000000005".into(),
                },
                state: State::Exited {
                    reason: ExitReason::Exited,
                },
                channel: RuntimeChannel::Node,
                logs: CursorRange {
                    oldest: 0,
                    latest: 42,
                },
                origin: LaunchOrigin::Direct,
            },
        };
        publish(&finished, &v3_node).unwrap();
        let decoded = read_receipt(dir.path()).unwrap().unwrap();
        assert_eq!(decoded.version, 3);
        assert_eq!(decoded.snapshot.channel, RuntimeChannel::Node);
        assert_eq!(decoded.snapshot.origin, LaunchOrigin::Direct);
        assert_eq!(Snapshot::from(decoded.snapshot).domain(), HostDomain::Node);

        // Unsupported future version (> 3) is rejected before decoding snapshot.
        for version in [0, RECEIPT_VERSION + 1, 99] {
            let future = format!(
                r#"{{
                    "version": {version},
                    "snapshot": {{ "future_only": true }}
                }}"#
            );
            std::fs::write(&finished, future).unwrap();
            let err = read_receipt(dir.path()).err().unwrap();
            assert!(
                err.to_string().contains("unsupported finished receipt version"),
                "{err:#}"
            );
        }
    }
}
