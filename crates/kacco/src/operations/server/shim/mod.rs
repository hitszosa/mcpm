//! Host operations for streaming launch and independent shim control.

use anyhow::{Context, Result, ensure};
use kacco_exec::{
    error::TippedError,
    operation::{Operation, StreamingOutput},
};
use kacco_lib::{
    download,
    local::mc::server::{
        authlib_injector,
        launch::{self, JavaExecutableNotFound},
    },
};

mod model;
use crate::server::shim::{self, PreparedLaunch, Request};
pub use model::*;

pub struct Launch;
impl Operation for Launch {
    const ID: &'static str = "server.shim.launch";
    type Input = LaunchInput;
    type Output = StreamingOutput<LaunchEvent>;
    async fn run(input: Self::Input) -> Result<Self::Output> {
        let backend_config = crate::config::current();
        Ok(StreamingOutput::new(move |sender| async move {
            let server =
                std::fs::canonicalize(&input.server).context("failed to resolve server root")?;
            crate::workspace::require_current(&server)?;
            ensure!(
                !input.launch_request_id.is_empty() && input.launch_request_id.len() <= 128,
                "invalid launch request id"
            );
            let communication = input
                .communication
                .unwrap_or(backend_config.server.defaults.communication);
            let prepared = {
                let (updates, mut progress) = tokio::sync::watch::channel::<
                    Option<(String, Option<(u64, Option<u64>)>)>,
                >(None);
                let observe = |event: launch::Event<'_>| {
                    sender.checkpoint()?;
                    let (message, bytes) = match event {
                        launch::Event::Stage(stage) => (
                            match stage {
                                launch::Stage::Configuration => "Reading launch configuration",
                                launch::Stage::LocalChecks => "Checking Java and launch arguments",
                                launch::Stage::JavaCapabilities => {
                                    "Checking Java argument-file support"
                                }
                                launch::Stage::Ready => "Launch preparation complete",
                            }
                            .to_owned(),
                            None,
                        ),
                        launch::Event::Authentication(event) => match event {
                            authlib_injector::Event::Checking => {
                                ("Checking authlib-injector".into(), None)
                            }
                            authlib_injector::Event::Resolving => {
                                ("Resolving authlib-injector release".into(), None)
                            }
                            authlib_injector::Event::Installing => {
                                ("Installing authlib-injector".into(), None)
                            }
                            authlib_injector::Event::Ready => {
                                ("authlib-injector ready".into(), None)
                            }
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
                                    updates
                                        .borrow()
                                        .as_ref()
                                        .map(|(message, _)| message.clone())
                                        .unwrap_or_else(|| "Downloading authlib-injector".into()),
                                    Some((received, total)),
                                ),
                                download::Event::Verifying => {
                                    ("Verifying authlib-injector download".into(), None)
                                }
                                download::Event::AttemptFailed { source, .. } => {
                                    (format!("Download attempt failed · {source}"), None)
                                }
                                download::Event::Completed { .. } => {
                                    ("Download complete".into(), None)
                                }
                            },
                        },
                    };
                    updates.send_replace(Some((message, bytes)));
                    Ok(())
                };
                let download_config = backend_config.download_config(&input.mirror_overrides)?;
                let prepare = launch::prepare_launch_with_defaults(
                    &server,
                    &input.overrides,
                    input.auth_jar_policy,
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
            // Check RCON configuration before creating `.mcpm/run`, truncating `shim.log`, or spawning a shim.
            if communication == Communication::Rcon {
                let settings = launch::rcon::Settings::from_plan(&prepared.plan)?;
                ensure!(
                    settings.is_some(),
                    "rcon mode requires enabled RCON and credentials in Minecraft properties"
                );
            }
            for warning in prepared.warnings {
                sender.send(LaunchEvent::Warning(warning)).await?;
            }
            sender.send(LaunchEvent::Starting).await?;
            let launched = shim::spawn_prepared(
                PreparedLaunch {
                    server,
                    plan: prepared.plan,
                    restart: prepared.restart,
                    argument_port: prepared.argument_port,
                    communication,
                    launch_request_id: input.launch_request_id,
                },
                &backend_config,
            )
            .await?;
            sender.send(LaunchEvent::Launched(launched)).await?;
            Ok(())
        }))
    }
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
    const ID: &'static str = "server.shim.inspect";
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
    const ID: &'static str = "server.shim.full_status";
    type Input = FullStatusInput;
    type Output = FullStatusOutput;
    async fn run(input: Self::Input) -> Result<Self::Output> {
        shim::full_status(input).await
    }
}

pub struct SubscribeStatus;
impl Operation for SubscribeStatus {
    const ID: &'static str = "server.shim.status";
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
    "server.shim.command",
    CommandInput,
    CommandResult,
    Command
);
pub struct SubscribeLogs;
impl Operation for SubscribeLogs {
    const ID: &'static str = "server.shim.logs";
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
    const ID: &'static str = "server.shim.commands";
    type Input = CommandsInput;
    type Output = StreamingOutput<CommandEvent>;
    async fn run(input: Self::Input) -> Result<Self::Output> {
        let shim_config = crate::config::current().shim;
        Ok(StreamingOutput::new(move |sender| async move {
            shim::subscribe_commands(input, shim_config, sender).await
        }))
    }
}
forwarding_operation!(Kill, "server.shim.kill", ControlInput, KillResult, Kill);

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
