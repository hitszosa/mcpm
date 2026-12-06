//! Launch preparation and read-only command composition for local Velocity node workspaces.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use super::{NodeOverrides, Platform, WorkspaceLock, configuration_files, decode_node, read_snapshot_locked};
use crate::local::{
    java::{command::JavaCommand, executable},
    managed::{
        process::{
            ArgumentPort, JavaConfig, LaunchPlan, Stage, needs_argument_file,
            velocity_argument_port, verify_argument_file_support,
        },
        restart::RestartPolicy,
    },
};

/// Single-read preparation output pairing immutable Java input with derived Velocity context.
#[derive(Debug, Clone)]
pub struct PreparedNodeLaunch {
    pub plan: LaunchPlan,
    pub restart: RestartPolicy,
    pub argument_port: ArgumentPort,
}

/// Configured Velocity argv, without resolving Java or probing runtime capabilities.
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
    progress: &(impl Fn(Stage) -> Result<()> + ?Sized),
) -> Result<PreparedNodeLaunch> {
    prepare_launch_with_defaults(root, overrides, &JavaConfig::default(), progress).await
}

/// Prepares a single-run [`PreparedNodeLaunch`] (`LaunchPlan`, validated `RestartPolicy`, and
/// CLI `ArgumentPort`) from one locked snapshot using Host-configured [`JavaConfig`] defaults.
pub async fn prepare_launch_with_defaults(
    root: &Path,
    overrides: &NodeOverrides,
    java_defaults: &JavaConfig,
    progress: &(impl Fn(Stage) -> Result<()> + ?Sized),
) -> Result<PreparedNodeLaunch> {
    java_defaults.validate()?;
    progress(Stage::Configuration)?;
    let root = std::fs::canonicalize(root).context("failed to resolve local node root")?;
    let snapshot = {
        let lock = WorkspaceLock::acquire_read(&root)?;
        read_snapshot_locked(&root, &lock, overrides)?
    };
    let mut config = snapshot.config;
    let restart = std::mem::take(&mut config.restart_on);
    let revision = snapshot.revision;
    progress(Stage::LocalChecks)?;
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
    let argument_port = velocity_argument_port(config.proxy.port, &config.proxy.extra_arguments);
    let jvm = config.jvm_arguments();
    let application = config.proxy_arguments();
    let command = JavaCommand {
        jvm,
        entry: config.entry,
        application,
    };
    let arguments = command.arguments();
    let argument_file = needs_argument_file(&arguments);
    if argument_file {
        progress(Stage::JavaCapabilities)?;
        verify_argument_file_support(
            &executable,
            &directory,
            &environment,
            java_defaults.capability_probe_timeout,
        )?;
    }
    progress(Stage::Ready)?;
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

/// Describes the configured Velocity startup command without resolving Java.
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
    let application = config.proxy_arguments();
    let command = JavaCommand {
        jvm,
        entry: config.entry,
        application,
    };
    Ok(Some(CommandDescription {
        executable,
        directory,
        arguments: command.arguments(),
        windows: Platform::current() == Platform::Windows,
    }))
}
