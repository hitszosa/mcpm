//! Launch preparation and read-only command composition for local Velocity node workspaces.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use super::{
    NodeConfig, NodeOverrides, Platform, WorkspaceLock, configuration_files, decode_node,
    read_snapshot_locked,
};
use crate::{
    download::Downloader,
    local::{
        java::{command::JavaCommand, executable},
        managed::{
            authlib_injector::{self, JarPolicy},
            process::{
                ArgumentPort, JavaConfig, LaunchPlan, PrepareEvent, Stage, needs_argument_file,
                velocity_argument_port, verify_argument_file_support,
            },
            restart::RestartPolicy,
        },
    },
};

/// Single-read preparation output pairing immutable Java input with derived Velocity context.
#[derive(Debug, Clone)]
pub struct PreparedNodeLaunch {
    pub plan: LaunchPlan,
    pub restart: RestartPolicy,
    pub argument_port: ArgumentPort,
}

/// Configured Velocity argv, without resolving Java, probing capabilities, or preparing downloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandDescription {
    pub executable: String,
    pub directory: PathBuf,
    pub arguments: Vec<String>,
    pub windows: bool,
}

/// Prepares a [`PreparedNodeLaunch`] using default Java lookup settings.
pub async fn prepare_launch_with_progress(
    root: &Path,
    overrides: &NodeOverrides,
    auth_policy: Option<JarPolicy>,
    downloader: impl FnOnce() -> Result<Downloader>,
    progress: &(impl Fn(PrepareEvent<'_>) -> Result<()> + ?Sized),
) -> Result<PreparedNodeLaunch> {
    prepare_launch_with_defaults(
        root,
        overrides,
        auth_policy,
        &JavaConfig::default(),
        downloader,
        progress,
    )
    .await
}

/// Prepares a single-run [`PreparedNodeLaunch`] (`LaunchPlan`, validated `RestartPolicy`, and
/// CLI `ArgumentPort`) from one locked snapshot using Host-configured [`JavaConfig`] defaults.
pub async fn prepare_launch_with_defaults(
    root: &Path,
    overrides: &NodeOverrides,
    auth_policy: Option<JarPolicy>,
    java_defaults: &JavaConfig,
    downloader: impl FnOnce() -> Result<Downloader>,
    progress: &(impl Fn(PrepareEvent<'_>) -> Result<()> + ?Sized),
) -> Result<PreparedNodeLaunch> {
    java_defaults.validate()?;
    progress(PrepareEvent::Stage(Stage::Configuration))?;
    let root = std::fs::canonicalize(root).context("failed to resolve local node root")?;
    let snapshot = {
        let lock = WorkspaceLock::acquire_read(&root)?;
        read_snapshot_locked(&root, &lock, overrides)?
    };
    let mut config = snapshot.config;
    let restart = std::mem::take(&mut config.restart_on);
    let revision = snapshot.revision;
    progress(PrepareEvent::Stage(Stage::LocalChecks))?;
    let directory = std::fs::canonicalize(
        root.join(config.process.working_directory.as_deref().unwrap_or(".")),
    )
    .context("failed to resolve Java working directory")?;
    ensure!(
        directory.is_dir(),
        "Java working directory is not a directory"
    );
    let environment = executable::merge_environment(&config.process.environment);
    let executable = executable::resolve(
        &root,
        java_defaults.effective_executable(config.java.executable.as_deref()),
        &environment,
    )?;
    let jvm = config.jvm_arguments();
    let managed = authlib_injector::preflight(
        &root,
        &directory,
        &jvm,
        config.authlib_injector.as_ref(),
        auth_policy,
        &|event| progress(PrepareEvent::Authentication(event)),
    )?;
    let argument_port = velocity_argument_port(config.proxy.port, &config.proxy.extra_arguments);
    let command = compose_command(&root, config, jvm)?;
    let arguments = command.arguments();
    let argument_file = needs_argument_file(&arguments);
    if argument_file {
        progress(PrepareEvent::Stage(Stage::JavaCapabilities))?;
        verify_argument_file_support(
            &executable,
            &directory,
            &environment,
            java_defaults.capability_probe_timeout,
        )?;
    }
    // Local validation and capability probes precede any installation or network request.
    if managed {
        authlib_injector::prepare_with_progress(
            &root,
            auth_policy.unwrap_or_default(),
            downloader,
            &|event| progress(PrepareEvent::Authentication(event)),
        )
        .await?;
    }
    progress(PrepareEvent::Stage(Stage::Ready))?;
    Ok(PreparedNodeLaunch {
        plan: LaunchPlan::new(
            executable,
            directory,
            environment,
            command,
            argument_file,
            revision,
        ),
        restart,
        argument_port,
    })
}

/// Describes the configured Velocity startup command without resolving Java or preparing downloads.
/// Missing `node.toml` yields `Ok(None)`; invalid `node.toml` returns an error.
pub fn describe(root: &Path) -> Result<Option<CommandDescription>> {
    describe_with_java(root, &JavaConfig::default())
}

/// Like [`describe`], using Host-configured [`JavaConfig`] defaults when `java.executable` is omitted.
pub fn describe_with_java(
    root: &Path,
    java_defaults: &JavaConfig,
) -> Result<Option<CommandDescription>> {
    java_defaults.validate()?;
    let root = std::fs::canonicalize(root).context("failed to resolve node directory")?;
    let _lock = WorkspaceLock::acquire_read(&root)?;
    let files = configuration_files(&root)?;
    if !files.node_toml {
        return Ok(None);
    }
    let text = std::fs::read_to_string(root.join("node.toml"))
        .context("failed to read node-root node.toml")?;
    let config = decode_node(&text)?;
    let executable = java_defaults
        .effective_executable(config.java.executable.as_deref())
        .to_owned();
    let directory = root.join(config.process.working_directory.as_deref().unwrap_or("."));
    let jvm = config.jvm_arguments();
    let command = compose_command(&root, config, jvm)?;
    Ok(Some(CommandDescription {
        executable,
        directory,
        arguments: command.arguments(),
        windows: Platform::current() == Platform::Windows,
    }))
}

/// Zero-side-effect local preflight for a decoded [`NodeConfig`]'s authlib-injector settings:
/// validates `--auth-jar-policy`, manual JAR existence, duplicate `-javaagent:` conflicts,
/// and resolved agent path legality without network access or progress callbacks.
pub fn preflight_auth(
    root: &Path,
    directory: &Path,
    config: &NodeConfig,
    auth_policy: Option<JarPolicy>,
) -> Result<bool> {
    let jvm = config.jvm_arguments();
    authlib_injector::preflight(
        root,
        directory,
        &jvm,
        config.authlib_injector.as_ref(),
        auth_policy,
        &|_| Ok(()),
    )
}

/// Composes validated node JVM, authlib-injector, entry, and proxy arguments in one shared order.
fn compose_command(root: &Path, config: NodeConfig, mut jvm: Vec<String>) -> Result<JavaCommand> {
    if let Some(auth) = &config.authlib_injector {
        let path = authlib_injector::resolve_jar_path(root, auth);
        jvm.extend(auth.arguments(&path)?);
    }
    let application = config.proxy_arguments();
    Ok(JavaCommand {
        jvm,
        entry: config.entry,
        application,
    })
}
