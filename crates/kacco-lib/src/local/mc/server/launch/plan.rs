//! Creates the single validated local Java execution plan from server-root configuration.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use super::{Event, Stage};
use crate::{
    download::Downloader,
    local::{
        java::{command, executable},
        managed::process::{needs_argument_file, verify_argument_file_support},
        mc::server::{
            authlib_injector::{self, JarPolicy},
            config::{self, ArgumentPort, Platform},
            restart::RestartPolicy,
        },
    },
};

pub use crate::local::managed::process::LaunchPlan;

/// Reads configuration under a short shared lock, then resolves the Java executable.
/// No source scripts, legacy start snapshots or server.properties are consulted.
pub async fn prepare(
    root: &Path,
    downloader: impl FnOnce() -> Result<Downloader>,
) -> Result<LaunchPlan> {
    prepare_with_overrides(
        root,
        &config::ConfigurationOverrides::default(),
        None,
        downloader,
    )
    .await
}

/// Builds a plan from the effective launch-only configuration without rewriting either file.
pub async fn prepare_with_overrides(
    root: &Path,
    overrides: &config::ConfigurationOverrides,
    auth_policy: Option<JarPolicy>,
    downloader: impl FnOnce() -> Result<Downloader>,
) -> Result<LaunchPlan> {
    prepare_with_progress(root, overrides, auth_policy, downloader, &|_| Ok(())).await
}

/// Single-read preparation output pairing immutable Java input with derived server context.
#[derive(Debug, Clone)]
pub struct PreparedLaunch {
    pub plan: LaunchPlan,
    pub restart: RestartPolicy,
    pub argument_port: ArgumentPort,
    pub warnings: Vec<config::JvmOverrideWarning>,
}

/// Observes preparation through a caller-owned callback without changing plan ownership.
pub async fn prepare_with_progress(
    root: &Path,
    overrides: &config::ConfigurationOverrides,
    auth_policy: Option<JarPolicy>,
    downloader: impl FnOnce() -> Result<Downloader>,
    progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
) -> Result<LaunchPlan> {
    prepare_launch_with_progress(root, overrides, auth_policy, downloader, progress)
        .await
        .map(|prepared| prepared.plan)
}

/// Prepares the single-run [`PreparedLaunch`] ([`LaunchPlan`], validated [`RestartPolicy`],
/// and command-line [`ArgumentPort`]) from one locked configuration snapshot.
pub async fn prepare_launch_with_progress(
    root: &Path,
    overrides: &config::ConfigurationOverrides,
    auth_policy: Option<JarPolicy>,
    downloader: impl FnOnce() -> Result<Downloader>,
    progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
) -> Result<PreparedLaunch> {
    prepare_launch_with_defaults(
        root,
        overrides,
        auth_policy,
        &crate::local::mc::server::ServerJavaConfig::default(),
        downloader,
        progress,
    )
    .await
}

/// Prepares the single-run [`PreparedLaunch`] using Host-configured Java defaults.
pub async fn prepare_launch_with_defaults(
    root: &Path,
    overrides: &config::ConfigurationOverrides,
    auth_policy: Option<JarPolicy>,
    java_defaults: &crate::local::mc::server::ServerJavaConfig,
    downloader: impl FnOnce() -> Result<Downloader>,
    progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
) -> Result<PreparedLaunch> {
    java_defaults.validate()?;
    progress(Event::Stage(Stage::Configuration))?;
    let root = std::fs::canonicalize(root).context("failed to resolve local server root")?;
    let snapshot = {
        let lock = config::ServerLock::acquire_read(&root)?;
        config::read_snapshot_locked(&root, &lock, overrides)?
    };
    let mut launch = snapshot.launch;
    let mut conf = snapshot.conf;
    let restart = std::mem::take(&mut conf.restart_on);
    let revision = snapshot.revision;
    progress(Event::Stage(Stage::LocalChecks))?;
    ensure!(
        launch
            .platform
            .is_none_or(|platform| platform == Platform::current()),
        "launch.toml targets a different platform; explicitly reimport a native start script"
    );
    let directory = std::fs::canonicalize(
        root.join(launch.process.working_directory.as_deref().unwrap_or(".")),
    )
    .context("failed to resolve Java working directory")?;
    ensure!(
        directory.is_dir(),
        "Java working directory is not a directory"
    );
    let environment = executable::merge_environment(&launch.process.environment);
    let executable = executable::resolve(
        &root,
        java_defaults.effective_executable(conf.java.executable.as_deref()),
        &environment,
    )?;
    let warnings = config::detect_jvm_overrides(&launch, &conf);
    let jvm = super::description::base_jvm(&mut launch, &conf)?;
    let managed = conf
        .authlib_injector
        .as_ref()
        .is_some_and(|auth| auth.manual_jar().is_none());
    ensure!(
        auth_policy.is_none() || managed,
        "--auth-jar-policy requires an enabled authlib-injector configuration with a managed JAR"
    );
    if let Some(auth) = &conf.authlib_injector {
        let path = match auth.manual_jar() {
            Some(path) => {
                progress(Event::Authentication(authlib_injector::Event::Checking))?;
                let path = authlib_injector::manual(&root, path)?;
                progress(Event::Authentication(authlib_injector::Event::Ready))?;
                path
            }
            None => authlib_injector::managed_path(&root),
        };
        validate_agents(&jvm, &directory, &path)?;
    }
    let argument_port = config::argument_port(
        &launch.application.extra_arguments,
        conf.server.port,
        &conf.application.extra_arguments,
    );
    let command = super::description::finish_command(&root, launch, conf, jvm)?;
    let arguments = command.arguments();
    let argument_file = needs_argument_file(&arguments);
    if argument_file {
        progress(Event::Stage(Stage::JavaCapabilities))?;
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
            &|event| progress(Event::Authentication(event)),
        )
        .await?;
    }
    progress(Event::Stage(Stage::Ready))?;
    Ok(PreparedLaunch {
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
        warnings,
    })
}

fn validate_agents(arguments: &[String], directory: &Path, configured: &Path) -> Result<()> {
    let configured = agent_location(configured);
    for (name, _) in command::jvm_options(arguments) {
        if let Some(path) = name.strip_prefix("-javaagent:") {
            let path = directory.join(path);
            let location = agent_location(&path);
            let same = location == configured;
            #[cfg(windows)]
            let same = same
                || location
                    .as_os_str()
                    .as_encoded_bytes()
                    .eq_ignore_ascii_case(configured.as_os_str().as_encoded_bytes());
            ensure!(
                !same && !authlib_injector::is_agent(&path),
                "authlib-injector agent is configured both as a structured table and a raw JVM argument: {path:?}"
            );
        }
    }
    Ok(())
}

/// Resolves existing prefixes while retaining a missing installation tail for duplicate checks.
fn agent_location(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                result.pop();
            }
            _ => {
                result.push(component.as_os_str());
                if let Ok(resolved) = std::fs::canonicalize(&result) {
                    result = resolved;
                }
            }
        }
    }
    result
}
