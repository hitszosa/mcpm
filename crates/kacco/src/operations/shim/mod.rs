//! Domain-neutral Host operations for streaming launch and independent shim control across
//! Minecraft Server and Velocity Node workspaces.

use std::{num::NonZeroU16, path::PathBuf};

use anyhow::{Context, Result, bail, ensure};
use kacco_exec::{
    error::TippedError,
    operation::{Operation, StreamSender, StreamingOutput},
};
use kacco_lib::{
    download,
    local::{
        managed::{
            authlib_injector,
            process::{ArgumentPort, JavaExecutableNotFound, PrepareEvent, Stage},
        },
        mc::server::{
            config::ConfigurationOverrides as ServerOverrides, launch as server_launch, properties,
        },
        node::config::ClusterPortPolicy,
    },
};

use crate::{
    cluster,
    config::BackendConfig,
    shim::{self, LaunchMode, PreparedLaunch, Request},
    workspace::HostDomain,
};

mod model;
pub use model::*;
mod stop;
pub use stop::*;

pub struct Launch;
impl Operation for Launch {
    const ID: &'static str = "shim.launch";
    type Input = LaunchInput;
    type Output = StreamingOutput<LaunchEvent>;
    async fn run(input: Self::Input) -> Result<Self::Output> {
        let backend_config = crate::config::current();
        Ok(StreamingOutput::new(move |sender| async move {
            let server =
                std::fs::canonicalize(&input.server).context("failed to resolve workspace root")?;
            let domain =
                crate::workspace::resolve_host_domain(&server, input.target.expected_domain())?;
            crate::workspace::require_current_for_domain(&server, domain)?;
            ensure!(
                !input.launch_request_id.is_empty() && input.launch_request_id.len() <= 128,
                "invalid launch request id"
            );

            if let Some(cluster_child) = input.cluster_child {
                cluster::launch::launch_cluster_child(
                    cluster_child,
                    server,
                    domain,
                    input.target,
                    input.overrides,
                    input.auth,
                    input.launch_request_id,
                    input.no_cluster,
                    &backend_config,
                    &sender,
                )
                .await?;
                return Ok(());
            }

            match (domain, input.target) {
                (
                    HostDomain::Server,
                    LaunchTarget::Auto {
                        server_options: options,
                    }
                    | LaunchTarget::Server { options },
                ) => {
                    let overrides = input.overrides.bind_server()?;
                    let launched = launch_server_workspace(
                        ServerWorkspaceLaunch {
                            server,
                            options,
                            auth: input.auth,
                            overrides,
                            launch_request_id: input.launch_request_id,
                            no_cluster: input.no_cluster,
                            origin: LaunchOrigin::Direct,
                            cluster_port_check: None,
                        },
                        &backend_config,
                        &sender,
                    )
                    .await?;
                    sender.send(LaunchEvent::Launched(launched)).await?;
                }
                (HostDomain::Node, LaunchTarget::Auto { server_options }) => {
                    reject_server_only_options_on_node(&server_options)?;
                    cluster::launch::launch_top_level_node(
                        server,
                        input.overrides,
                        input.auth,
                        input.launch_request_id,
                        input.no_cluster,
                        &backend_config,
                        &sender,
                    )
                    .await?;
                }
                (HostDomain::Node, LaunchTarget::Node) => {
                    cluster::launch::launch_top_level_node(
                        server,
                        input.overrides,
                        input.auth,
                        input.launch_request_id,
                        input.no_cluster,
                        &backend_config,
                        &sender,
                    )
                    .await?;
                }
                (HostDomain::Server, LaunchTarget::Node)
                | (HostDomain::Node, LaunchTarget::Server { .. }) => {
                    unreachable!("resolve_host_domain enforces expected_domain")
                }
            }
            Ok(())
        }))
    }
}

/// Parameters for launching one Minecraft Server workspace with streaming progress events.
pub(crate) struct ServerWorkspaceLaunch {
    pub server: PathBuf,
    pub options: ServerLaunchOptions,
    pub auth: AuthLaunchOptions,
    pub overrides: ServerOverrides,
    pub launch_request_id: String,
    pub no_cluster: bool,
    pub origin: LaunchOrigin,
    /// When launched as a cluster child, asserts the resolved `argument_port` agrees with the
    /// parent's port policy and allocated/inherited port.
    pub cluster_port_check: Option<(ClusterPortPolicy, NonZeroU16)>,
}

/// Prepares, validates, and spawns a Minecraft Server workspace, emitting progress, warnings,
/// and `Starting` events on `sender` and returning the spawned [`Launched`] handle.
pub(crate) async fn launch_server_workspace(
    req: ServerWorkspaceLaunch,
    backend_config: &BackendConfig,
    sender: &StreamSender<LaunchEvent>,
) -> Result<Launched> {
    if req.no_cluster {
        bail!(
            "--no-cluster is only supported for Velocity Node workspaces, not Minecraft Server workspaces"
        );
    }
    let communication = req
        .options
        .communication
        .unwrap_or(backend_config.server.defaults.communication);
    let prepared = {
        let (updates, mut progress) = tokio::sync::watch::channel::<Option<ProgressUpdate>>(None);
        let observe = |event: PrepareEvent<'_>| publish_prepare_event(event, &updates, sender);
        let download_config = backend_config.download_config(&req.auth.mirror_overrides)?;
        let prepare = server_launch::prepare_launch_with_defaults(
            &req.server,
            &req.overrides,
            req.auth.auth_jar_policy,
            &backend_config.server.java,
            || crate::config::BackendConfig::build_downloader_from_config(&download_config),
            &observe,
        );
        tokio::pin!(prepare);
        loop {
            tokio::select! {
                result = &mut prepare => break result.map_err(attach_executable_tip)?,
                changed = progress.changed() => {
                    changed?;
                    let event = progress.borrow_and_update().clone();
                    if let Some((message, bytes)) = event {
                        sender.send(LaunchEvent::Progress { message, bytes }).await?;
                    }
                }
            }
        }
    };
    sender.checkpoint()?;
    if let Some((policy, target_port)) = req.cluster_port_check {
        match policy {
            ClusterPortPolicy::Auto | ClusterPortPolicy::Fixed(_) => {
                ensure!(
                    prepared.argument_port == ArgumentPort::Specified(target_port),
                    "child server {} application extraArguments conflict with assigned cluster port {target_port}",
                    req.server.display()
                );
            }
            ClusterPortPolicy::Inherit => match prepared.argument_port {
                ArgumentPort::NotSpecified => {
                    let properties_path = prepared.plan.directory().join("server.properties");
                    let props = properties::Properties::read_selected(
                        &properties_path,
                        &["server-port"],
                    )?;
                    let matches = match props.as_ref().map(|p| p.server_port()).transpose()? {
                        Some(properties::PortField::Valid(port)) => port == target_port,
                        _ => false,
                    };
                    ensure!(
                        matches,
                        "child server {} launch overrides cleared its configured port, conflicting with inherited cluster port {target_port}",
                        req.server.display()
                    );
                }
                ArgumentPort::Specified(port) if port == target_port => {}
                ArgumentPort::Specified(port) => bail!(
                    "child server {} application extraArguments override port to {port}, conflicting with inherited cluster port {target_port}",
                    req.server.display()
                ),
                ArgumentPort::Unknown => bail!(
                    "child server {} application extraArguments produce an ambiguous port, conflicting with inherited cluster port {target_port}",
                    req.server.display()
                ),
            },
        }
    }
    // Check RCON configuration before creating `.mcpm/run`, truncating `shim.log`, or spawning a shim.
    if communication == Communication::Rcon {
        let settings = server_launch::rcon::Settings::from_plan(&prepared.plan)?;
        ensure!(
            settings.is_some(),
            "rcon mode requires enabled RCON and credentials in Minecraft properties"
        );
    }
    for warning in prepared.warnings {
        sender
            .send(LaunchEvent::Warning(LaunchWarning::JvmOverride(warning)))
            .await?;
    }
    let prepared = PreparedLaunch {
        server: req.server,
        mode: LaunchMode::Server { communication },
        plan: prepared.plan,
        restart: prepared.restart,
        argument_port: prepared.argument_port,
        launch_request_id: req.launch_request_id,
        run_id: None,
        origin: req.origin,
    };
    sender.send(LaunchEvent::Starting).await?;
    shim::spawn_prepared(prepared, backend_config).await
}

macro_rules! forwarding_operation {
    ($name:ident, $id:literal, $input:ty, $output:ty, $variant:ident) => {
        pub struct $name;
        impl Operation for $name {
            const ID: &'static str = $id;
            type Input = $input;
            type Output = $output;
            async fn run(input: Self::Input) -> Result<Self::Output> {
                shim::call(Request::$variant(input))
                    .await
                    .map(|(output, _)| output)
            }
        }
    };
}

pub struct Inspect;
impl Operation for Inspect {
    const ID: &'static str = "shim.inspect";
    type Input = InspectInput;
    type Output = Snapshot;
    async fn run(input: Self::Input) -> Result<Self::Output> {
        let (mut snapshot, server) = shim::call::<Snapshot>(Request::Inspect(input)).await?;
        if let Some(server) = server {
            snapshot.reference.server = server;
        }
        Ok(snapshot)
    }
}

pub struct FullStatus;
impl Operation for FullStatus {
    const ID: &'static str = "shim.full_status";
    type Input = FullStatusInput;
    type Output = FullStatusOutput;
    async fn run(input: Self::Input) -> Result<Self::Output> {
        shim::full_status(input).await
    }
}

pub struct SubscribeStatus;
impl Operation for SubscribeStatus {
    const ID: &'static str = "shim.status";
    type Input = StatusInput;
    type Output = StreamingOutput<Snapshot>;
    async fn run(input: Self::Input) -> Result<Self::Output> {
        let shim_config = crate::config::current().shim;
        Ok(StreamingOutput::new(move |sender| async move {
            shim::subscribe_status(input, shim_config, sender).await
        }))
    }
}

forwarding_operation!(
    Command,
    "shim.command",
    CommandInput,
    CommandResult,
    Command
);

pub struct SubscribeLogs;
impl Operation for SubscribeLogs {
    const ID: &'static str = "shim.logs";
    type Input = LogsInput;
    type Output = StreamingOutput<LogBatch>;
    async fn run(input: Self::Input) -> Result<Self::Output> {
        let shim_config = crate::config::current().shim;
        Ok(StreamingOutput::new(move |sender| async move {
            shim::subscribe_logs(input, shim_config, sender).await
        }))
    }
}

pub struct SubscribeCommands;
impl Operation for SubscribeCommands {
    const ID: &'static str = "shim.commands";
    type Input = CommandsInput;
    type Output = StreamingOutput<CommandEvent>;
    async fn run(input: Self::Input) -> Result<Self::Output> {
        let shim_config = crate::config::current().shim;
        Ok(StreamingOutput::new(move |sender| async move {
            shim::subscribe_commands(input, shim_config, sender).await
        }))
    }
}

forwarding_operation!(Kill, "shim.kill", ControlInput, KillResult, Kill);

pub(crate) fn reject_server_only_options_on_node(options: &ServerLaunchOptions) -> Result<()> {
    if options.communication.is_some() {
        bail!(
            "-c/--communication is only supported for Minecraft Server workspaces, not Velocity Node workspaces; Velocity always uses stdin"
        );
    }
    if options.require_rcon_support {
        bail!(
            "--wait rcon is not supported for Velocity Node workspaces; Velocity does not support RCON"
        );
    }
    Ok(())
}

/// Formatted launch preparation progress update carrying a display message and optional byte counts.
pub(crate) type ProgressUpdate = (String, Option<(u64, Option<u64>)>);

/// Formats a domain-neutral launch [`PrepareEvent`] into a progress message and optional byte count.
pub(crate) fn format_prepare_event(
    event: PrepareEvent<'_>,
    previous_message: Option<&str>,
) -> ProgressUpdate {
    match event {
        PrepareEvent::Stage(stage) => (stage_message(stage), None),
        PrepareEvent::Authentication(event) => match event {
            authlib_injector::Event::Checking => ("Checking authlib-injector".into(), None),
            authlib_injector::Event::Resolving => {
                ("Resolving authlib-injector release".into(), None)
            }
            authlib_injector::Event::Installing => ("Installing authlib-injector".into(), None),
            authlib_injector::Event::Ready => ("authlib-injector ready".into(), None),
            authlib_injector::Event::Download(event) => match event {
                download::Event::AttemptStarted { kind, source } => match kind {
                    download::RequestKind::Metadata => (
                        format!("Resolving authlib-injector release · {source}"),
                        None,
                    ),
                    download::RequestKind::File => (
                        format!("Downloading authlib-injector · {source}"),
                        Some((0, None)),
                    ),
                },
                download::Event::Bytes { received, total } => (
                    previous_message
                        .map(str::to_owned)
                        .unwrap_or_else(|| "Downloading authlib-injector".into()),
                    Some((received, total)),
                ),
                download::Event::Verifying => ("Verifying authlib-injector download".into(), None),
                download::Event::AttemptFailed { source, .. } => {
                    (format!("Download attempt failed · {source}"), None)
                }
                download::Event::Completed { .. } => ("Download complete".into(), None),
            },
        },
    }
}

/// Checks stream cancellation and publishes a formatted [`PrepareEvent`] onto a progress watch channel.
pub(crate) fn publish_prepare_event(
    event: PrepareEvent<'_>,
    updates: &tokio::sync::watch::Sender<Option<ProgressUpdate>>,
    sender: &StreamSender<LaunchEvent>,
) -> Result<()> {
    sender.checkpoint()?;
    let previous = updates
        .borrow()
        .as_ref()
        .map(|(message, _)| message.clone());
    updates.send_replace(Some(format_prepare_event(event, previous.as_deref())));
    Ok(())
}

pub(crate) fn stage_message(stage: Stage) -> String {
    match stage {
        Stage::Configuration => "Reading launch configuration",
        Stage::LocalChecks => "Checking Java and launch arguments",
        Stage::JavaCapabilities => "Checking Java argument-file support",
        Stage::Ready => "Launch preparation complete",
    }
    .to_owned()
}

/// Attaches executable-not-found guidance when a launch failure originates from a missing Java binary.
pub(crate) fn attach_executable_tip(error: anyhow::Error) -> anyhow::Error {
    if let Some(not_found) = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<JavaExecutableNotFound>())
    {
        let tipped = TippedError::executable_not_found(&not_found.executable);
        return TippedError::new(error, tipped.local().cloned(), tipped.remote().cloned()).into();
    }
    error
}
