//! Domain-neutral Java process execution, launch planning primitives, argument-file transport
//! checks, CLI port evidence, and Host-level Java/restart default schemas.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs, io,
    num::NonZeroU16,
    path::{Component, Path, PathBuf},
    process::{ChildStderr, ChildStdin, ChildStdout},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    config::{duration_string, positive_duration},
    local::{
        java::{
            capabilities, command, executable,
            process::{ManagedProcess, ProcessSpec},
        },
        managed::restart::{
            DEFAULT_BACKOFF_INITIAL_DELAY, DEFAULT_BACKOFF_MAX_DELAY, DEFAULT_BACKOFF_MULTIPLIER,
            DEFAULT_BACKOFF_RESET_AFTER, DEFAULT_RESTART_DELAY, ExitMatcher, ExitMatchers,
            RestartAction, RestartMode, RestartPolicy, RestartRule, SimpleRule,
        },
    },
};

pub mod network;
pub mod port_set;

pub use crate::local::java::command::{JavaCommand, JavaEntry};
pub use crate::local::java::executable::JavaExecutableNotFound;
pub use crate::local::java::process::{ProcessOwnership, ProcessTree};
pub use port_set::{PortSet, PortSetError};

pub const DEFAULT_JAVA_EXECUTABLE: &str = "java";
pub const DEFAULT_JAVA_CAPABILITY_PROBE_TIMEOUT: Duration = Duration::from_secs(15);

/// Immutable execution input; only backend preparation can construct it.
#[derive(Clone, Serialize, Deserialize)]
pub struct LaunchPlan {
    #[serde(with = "native_path")]
    executable: PathBuf,
    #[serde(with = "native_path")]
    directory: PathBuf,
    #[serde(with = "native_environment")]
    environment: BTreeMap<OsString, OsString>,
    command: JavaCommand,
    argument_file: bool,
    revision: ConfigurationRevision,
}

impl std::fmt::Debug for LaunchPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaunchPlan")
            .field("executable", &self.executable)
            .field("directory", &self.directory)
            .finish_non_exhaustive()
    }
}

impl LaunchPlan {
    pub(crate) fn new(
        executable: PathBuf,
        directory: PathBuf,
        environment: BTreeMap<OsString, OsString>,
        command: JavaCommand,
        argument_file: bool,
        revision: ConfigurationRevision,
    ) -> Self {
        Self {
            executable,
            directory,
            environment,
            command,
            argument_file,
            revision,
        }
    }

    pub fn executable(&self) -> &Path {
        &self.executable
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn command(&self) -> &JavaCommand {
        &self.command
    }

    pub fn arguments(&self) -> Vec<String> {
        self.command.arguments()
    }

    pub fn environment(&self) -> &BTreeMap<OsString, OsString> {
        &self.environment
    }

    pub fn revision(&self) -> &ConfigurationRevision {
        &self.revision
    }
}

/// Content revision of workspace registration and launch configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigurationRevision {
    pub metadata_hash: String,
    pub launch_hash: String,
}

/// A process result, not an operation failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaunchExit {
    Code(u32),
    Signal(i32),
}

impl LaunchExit {
    pub fn shell_code(self) -> u32 {
        match self {
            Self::Code(code) => code,
            Self::Signal(signal) => 128 + signal as u32,
        }
    }
}

/// Owns Java and its private resources, independent of any attached frontend.
pub struct JavaProcess {
    inner: ManagedProcess,
}

impl JavaProcess {
    pub fn spawn(plan: LaunchPlan) -> Result<Self> {
        let arguments = plan.arguments();
        let inner = ManagedProcess::spawn(ProcessSpec {
            executable: &plan.executable,
            directory: &plan.directory,
            environment: &plan.environment,
            arguments: &arguments,
            argument_file: plan.argument_file,
        })?;
        Ok(Self { inner })
    }

    /// Identity of the directly spawned child process, never for discovery killing.
    pub fn id(&self) -> u32 {
        self.inner.id()
    }

    /// Read-only handle to the owned Java process tree (including wrapper descendants).
    pub fn process_tree(&self) -> ProcessTree {
        self.inner.process_tree()
    }

    pub fn take_stdin(&mut self) -> Option<ChildStdin> {
        self.inner.take_stdin()
    }

    pub fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.inner.take_stdout()
    }

    pub fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.inner.take_stderr()
    }

    pub fn try_wait(&mut self) -> Result<Option<LaunchExit>> {
        let Some(status) = self.inner.try_wait()? else {
            return Ok(None);
        };
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            if let Some(signal) = status.signal() {
                return Ok(Some(LaunchExit::Signal(signal)));
            }
        }
        Ok(Some(LaunchExit::Code(
            status
                .code()
                .context("Java exited without code or signal")? as u32,
        )))
    }

    pub fn kill(&mut self) -> Result<()> {
        self.inner.kill()
    }
}

/// Actual launch preparation boundaries, without an estimated overall percentage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Configuration,
    LocalChecks,
    JavaCapabilities,
    Ready,
}

/// Synchronous observation of launch preparation, including nested authentication work.
/// Observer errors abort preparation; returning a plan never implies process readiness.
#[derive(Debug, Clone, Copy)]
pub enum PrepareEvent<'a> {
    Stage(Stage),
    Authentication(crate::local::managed::authlib_injector::Event<'a>),
}

/// Command-line listening port evidence, without consulting runtime config files or guessing defaults.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "port", rename_all = "snake_case")]
pub enum ArgumentPort {
    Specified(NonZeroU16),
    NotSpecified,
    #[default]
    Unknown,
}

/// Cold-state deterministic listening port extracted from static configuration (CLI options and
/// runtime config files) without starting the process or guessing default ports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "port", rename_all = "snake_case")]
pub enum ConfiguredPort {
    /// A single unambiguous non-zero listening port was resolved statically.
    Port(NonZeroU16),
    /// Neither CLI options nor the runtime config file specify a port (or the config file is absent).
    Missing,
    /// CLI options are ambiguous/unrecognized or the runtime config file has an invalid port value.
    Unknown,
}

/// Parses an ASCII-decimal port in `1..=65535`, rejecting signs, whitespace, and `0`.
pub(crate) fn parse_nonzero_port(value: &str) -> Option<NonZeroU16> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

/// Extracts effective CLI port evidence for a Velocity proxy from structured `proxy.port`
/// and raw `proxy.extraArguments` following `ProxyOptions.java` (`-p` / `--port`).
///
/// Scans `configured` and `extra` together to match Velocity's `joptsimple` parser: returns
/// [`ArgumentPort::Specified`] only when a single valid non-zero port is supplied and all
/// `extra` options are recognized, and fails closed to [`ArgumentPort::Unknown`] on duplicate
/// `-p`/`--port` options, malformed port values, or unrecognized CLI options.
pub fn velocity_argument_port(configured: Option<u16>, extra: &[String]) -> ArgumentPort {
    let mut result = ArgumentPort::NotSpecified;
    let mut observe = |port: Option<NonZeroU16>| -> bool {
        result = match (result, port) {
            (ArgumentPort::NotSpecified, Some(port)) => ArgumentPort::Specified(port),
            _ => ArgumentPort::Unknown,
        };
        !matches!(result, ArgumentPort::Unknown)
    };
    if let Some(port) = configured
        && !observe(NonZeroU16::new(port))
    {
        return ArgumentPort::Unknown;
    }
    let mut index = 0;
    while let Some(argument) = extra.get(index) {
        if argument == "--" {
            break;
        }
        let (name, inline) = argument
            .split_once('=')
            .map_or((argument.as_str(), None), |(key, value)| (key, Some(value)));
        match name {
            "-p" | "--port" => {
                let raw = match inline {
                    Some(value) => value,
                    None => {
                        index += 1;
                        let Some(value) = extra.get(index) else {
                            return ArgumentPort::Unknown;
                        };
                        value.as_str()
                    }
                };
                if !observe(parse_nonzero_port(raw)) {
                    return ArgumentPort::Unknown;
                }
            }
            "--add-server" => {
                if inline.is_none() {
                    index += 1;
                    if extra.get(index).is_none() {
                        return ArgumentPort::Unknown;
                    }
                }
            }
            "--haproxy"
            | "--haproxy-protocol"
            | "--ignore-config-servers"
            | "-h"
            | "--help"
            | "-v"
            | "--version"
                if inline.is_none() => {}
            _ => return ArgumentPort::Unknown,
        }
        index += 1;
    }
    result
}

/// Host default Java runtime settings (`[java]` in `backend/server.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct JavaConfig {
    pub executable: String,
    #[serde(with = "positive_duration")]
    pub capability_probe_timeout: Duration,
}

impl Default for JavaConfig {
    fn default() -> Self {
        Self {
            executable: DEFAULT_JAVA_EXECUTABLE.to_owned(),
            capability_probe_timeout: DEFAULT_JAVA_CAPABILITY_PROBE_TIMEOUT,
        }
    }
}

impl JavaConfig {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.executable.trim().is_empty(),
            "server.java.executable must not be empty"
        );
        ensure!(
            !self.capability_probe_timeout.is_zero(),
            "server.java.capability_probe_timeout must be positive"
        );
        Ok(())
    }

    pub fn effective_executable<'a>(&'a self, configured: Option<&'a str>) -> &'a str {
        configured.unwrap_or(self.executable.as_str())
    }
}

/// Host default auto-restart backoff parameters and default `[[restart_on]]` rules
/// (`[restart]` in `backend/server.toml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RestartDefaultsConfig {
    #[serde(with = "duration_string")]
    pub default_delay: Duration,
    #[serde(with = "duration_string")]
    pub backoff_initial_delay: Duration,
    #[serde(with = "duration_string")]
    pub backoff_max_delay: Duration,
    pub backoff_multiplier: f64,
    #[serde(with = "positive_duration")]
    pub backoff_reset_after: Duration,
    pub default_on: Vec<RestartRule>,
}

impl Default for RestartDefaultsConfig {
    fn default() -> Self {
        Self {
            default_delay: DEFAULT_RESTART_DELAY,
            backoff_initial_delay: DEFAULT_BACKOFF_INITIAL_DELAY,
            backoff_max_delay: DEFAULT_BACKOFF_MAX_DELAY,
            backoff_multiplier: DEFAULT_BACKOFF_MULTIPLIER,
            backoff_reset_after: DEFAULT_BACKOFF_RESET_AFTER,
            default_on: vec![Self::default_watchdog_rule()],
        }
    }
}

impl RestartDefaultsConfig {
    /// Built-in `watchdog` rule active in newly generated server `conf.toml` files by default.
    pub fn default_watchdog_rule() -> RestartRule {
        RestartRule {
            name: Some("watchdog".to_owned()),
            action: RestartAction::Restart,
            mode: RestartMode::Simple(SimpleRule {
                exit_type: ExitMatchers(vec![ExitMatcher::Watchdog]),
                exit_codes: Vec::new(),
                max_runs: Some(3),
                window: Some("30m".to_owned()),
                delay: Some("5s".to_owned()),
            }),
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.backoff_initial_delay <= self.backoff_max_delay,
            "server.restart.backoff_initial_delay ({:?}) must not exceed backoff_max_delay ({:?})",
            self.backoff_initial_delay,
            self.backoff_max_delay
        );
        ensure!(
            self.backoff_multiplier.is_finite() && self.backoff_multiplier >= 1.0,
            "server.restart.backoff_multiplier must be finite and at least 1.0"
        );
        ensure!(
            !self.backoff_reset_after.is_zero(),
            "server.restart.backoff_reset_after must be positive"
        );
        RestartPolicy {
            rules: self.default_on.clone(),
        }
        .validate_with_defaults(self)?;
        Ok(())
    }
}

/// Safely resolves `<root>/<working_dir>/<filename>`, enforcing workspace confinement.
///
/// Rejects path traversal (`..`), absolute paths, symlink escapes across any existing
/// ancestor directory, MCPM reserved root entries (such as `.mcpm`), and symlink or
/// non-regular target files. A missing target file or missing intermediate directory inside
/// the workspace is permitted so callers can inspect or initialize it.
pub fn resolve_working_dir_file(
    root: &Path,
    working_dir: Option<&str>,
    filename: &str,
) -> Result<PathBuf> {
    validate_simple_filename(filename)?;
    let canonical_root = fs::canonicalize(root)
        .with_context(|| format!("failed to canonicalize workspace root {root:?}"))?;
    let mut rel = PathBuf::new();
    if let Some(cwd) = working_dir.filter(|value| !value.is_empty()) {
        append_safe_relative(&mut rel, Path::new(cwd))?;
    }
    if rel.as_os_str().is_empty() {
        return validate_target_regular_file(&canonical_root, filename);
    }
    ensure!(
        !is_reserved_root_path(&rel),
        "refusing to locate {filename} under reserved path {rel:?}"
    );
    let directory = canonical_root.join(&rel);

    // Inspect the deepest existing ancestor so missing subdirectories inside the workspace
    // are allowed while symlink escapes at any existing prefix are rejected.
    for dir in directory.ancestors() {
        match fs::symlink_metadata(dir) {
            Ok(_) => {
                let canonical_dir = fs::canonicalize(dir)
                    .with_context(|| format!("failed to canonicalize directory {dir:?}"))?;
                let meta = fs::metadata(&canonical_dir)
                    .with_context(|| format!("failed to inspect directory {canonical_dir:?}"))?;
                ensure!(
                    meta.is_dir(),
                    "Java working directory {directory:?} is not a directory"
                );
                let relative_dir = canonical_dir.strip_prefix(&canonical_root).with_context(|| {
                    format!(
                        "Java working directory {directory:?} escapes the workspace directory via symlink"
                    )
                })?;
                let tail = directory.strip_prefix(dir)?;
                let resolved = relative_dir.join(tail);
                ensure!(
                    !is_reserved_root_path(&resolved),
                    "refusing to locate {filename} under reserved path {resolved:?}"
                );
                return validate_target_regular_file(&canonical_dir.join(tail), filename);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound && dir != canonical_root => {}
            Err(error) => {
                return Err(error).with_context(|| format!("failed to inspect directory {dir:?}"));
            }
        }
    }
    unreachable!("canonical workspace root is an ancestor of the working directory")
}

/// Validates `<directory>/<filename>` in an already-confined working directory.
/// Missing files are permitted; symlinks (including dangling symlinks) and non-regular targets
/// are rejected.
pub fn validate_target_regular_file(directory: &Path, filename: &str) -> Result<PathBuf> {
    validate_simple_filename(filename)?;
    let target = directory.join(filename);
    match fs::symlink_metadata(&target) {
        Ok(meta) => {
            ensure!(
                !meta.file_type().is_symlink(),
                "refusing to use symlink {target:?} as {filename}"
            );
            ensure!(
                meta.is_file(),
                "refusing to use non-regular file {target:?} as {filename}"
            );
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| format!("failed to inspect {target:?}"));
        }
    }
    Ok(target)
}

fn validate_simple_filename(filename: &str) -> Result<()> {
    ensure!(
        !filename.is_empty()
            && !filename.contains('\0')
            && !filename.contains('/')
            && !filename.contains('\\')
            && filename != "."
            && filename != "..",
        "invalid configuration filename {filename:?}"
    );
    Ok(())
}

fn append_safe_relative(base: &mut PathBuf, candidate: &Path) -> Result<()> {
    for component in candidate.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => base.push(part),
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("process.workingDirectory path {candidate:?} escapes the workspace directory");
            }
        }
    }
    Ok(())
}

fn is_reserved_root_path(rel: &Path) -> bool {
    let Some(Component::Normal(first)) = rel.components().next() else {
        return false;
    };
    crate::config::layout::current().is_reserved_server_root_entry(first)
}

/// Decides whether `arguments` exceeds direct OS argv limits and requires a Java 9+ `@argfile`.
pub(crate) fn needs_argument_file(arguments: &[String]) -> bool {
    // Environment options belong to Java. Only the launcher's @file switch matters
    // when the backend itself needs to choose a transport for an oversized command.
    let estimated_length = arguments.iter().fold(0usize, |total, argument| {
        total.saturating_add(argument.len().saturating_mul(2).saturating_add(3))
    });
    estimated_length > if cfg!(windows) { 24_000 } else { 96_000 }
        || arguments.iter().any(|argument| argument.len() > 64_000)
}

/// Checks `JDK_JAVA_OPTIONS` and probes Java 9+ `@argfile` support when an oversized command needs it.
pub(crate) fn verify_argument_file_support(
    executable: &Path,
    directory: &Path,
    environment: &BTreeMap<OsString, OsString>,
    capability_probe_timeout: Duration,
) -> Result<()> {
    if let Some(value) = executable::environment_value(environment, "JDK_JAVA_OPTIONS") {
        let value = value
            .to_str()
            .context("cannot inspect JDK_JAVA_OPTIONS while preparing a Java argument file")?;
        let values = command::environment_options(value)?;
        ensure!(
            !values.iter().any(|value| value == "--disable-@files"),
            "JDK_JAVA_OPTIONS disables Java argument files; this command is too long to execute directly"
        );
    }
    ensure!(
        capabilities::argument_files(executable, directory, environment, capability_probe_timeout)?,
        "long commands require Java 9+ argument-file support"
    );
    Ok(())
}

// Native values cross the transport only to return to their originating Host.
mod native_path {
    use super::*;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        path.as_os_str().serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        OsString::deserialize(deserializer).map(PathBuf::from)
    }
}

mod native_environment {
    use super::*;
    use serde::{
        Deserializer, Serializer,
        de::{SeqAccess, Visitor},
    };

    pub fn serialize<S: Serializer>(
        environment: &BTreeMap<OsString, OsString>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(environment.iter())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<OsString, OsString>, D::Error> {
        struct Environment;
        impl<'de> Visitor<'de> for Environment {
            type Value = BTreeMap<OsString, OsString>;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a sequence of native environment key/value pairs")
            }

            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut sequence: A,
            ) -> Result<Self::Value, A::Error> {
                let mut environment = BTreeMap::new();
                while let Some((key, value)) = sequence.next_element()? {
                    environment.insert(key, value);
                }
                Ok(environment)
            }
        }
        deserializer.deserialize_seq(Environment)
    }
}
