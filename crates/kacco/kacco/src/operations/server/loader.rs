//! Host-side streaming orchestration for in-place mod loader installation (`server.loader.add`)
//! and shared loader installation helpers reused by `server.new`.
//!
//! Coordinates read-only preflight (with pending-journal recovery on detection), upstream
//! installer resolution, incremental `.kacco/.gitignore` updates, isolated staging execution
//! with multi-source `mcloader-injector` v0.1.1 fallback and structured event streaming,
//! pre-commit cancellation, exclusive lock publication via [`loader_install::publish_locked`],
//! and post-commit [`ServerInfo`] inspection without creating an empty `mods/` directory.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context, Result, bail};
use kacco_exec::operation::{Operation, StreamSender, StreamingOutput};
use kacco_lib::{
    download::{
        self, Downloader,
        loader::{self, InstallerKind},
    },
    local::mc::server::{
        MinecraftServer, MinecraftServerError, config, launch,
        loader_install::{
            self, InjectorEvent, InjectorPlan, InstallEvent, InstallRequest, InstallerFailed,
            MirrorAgentSpec, PendingPublication, PreflightSnapshot, StagingDir,
        },
    },
};
use serde::{Deserialize, Serialize};

use super::info::{ServerInfo, StartCommand};
use crate::{shim, workspace};

const INSTALLER_EVENT_CHANNEL_CAPACITY: usize = 128;

/// Streaming operation converting an existing Vanilla server into a Modded server in place.
pub struct AddLoader;

impl Operation for AddLoader {
    const ID: &'static str = "server.loader.add";
    type Input = AddLoaderInput;
    type Output = StreamingOutput<AddLoaderEvent>;

    async fn run(input: AddLoaderInput) -> Result<Self::Output> {
        let backend_config = crate::config::current();
        Ok(StreamingOutput::new(move |sender| async move {
            let downloader = backend_config.build_downloader(&input.mirror_overrides)?;
            let server_info = install_on_existing_server(
                input.path,
                input.family,
                input.loader_version,
                input.force,
                &downloader,
                None,
                backend_config,
                &sender,
                Some,
            )
            .await?;
            let _ = sender
                .send(AddLoaderEvent::Completed(Box::new(server_info)))
                .await;
            Ok(())
        }))
    }
}

/// Request payload for `server.loader.add`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddLoaderInput {
    pub path: PathBuf,
    pub family: InstallerKind,
    #[serde(default)]
    pub loader_version: Option<String>,
    #[serde(default)]
    pub mirror_overrides: crate::config::MirrorOverrides,
    #[serde(default)]
    pub force: bool,
}

/// Loader family and optional requested version shared with `server.new`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoaderRequest {
    pub family: InstallerKind,
    #[serde(default)]
    pub version: Option<String>,
}

/// Resolved canonical loader target frozen during `server.new` preparation before any disk write.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PreparedLoader {
    pub family: InstallerKind,
    pub loader_version: String,
}

/// Streaming event contract for multi-source instrumented installer execution.
#[derive(Debug, Serialize, Deserialize)]
pub enum AddLoaderEvent {
    Stage {
        stage: AddLoaderStage,
        message: String,
    },
    DownloadProgress {
        message: String,
        received: u64,
        total: Option<u64>,
    },
    InstallerStarted {
        sources: Vec<String>,
    },
    InstallerActivity(InstallerActivity),
    Notice(String),
    Completed(Box<ServerInfo>),
}

/// High-level execution stages reported over [`AddLoaderEvent::Stage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddLoaderStage {
    Preflight,
    Resolve,
    Download,
    Install,
    Verify,
    Publish,
}

/// Live installer activity streamed during the [`AddLoaderStage::Install`] stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InstallerActivity {
    Download {
        source: String,
        url: String,
        target: String,
    },
    Fallback {
        from: String,
        to: String,
        url: String,
        target: String,
        reason: String,
    },
    Stdout {
        line: String,
    },
}

/// Ensures the blocking installer cancellation flag is flipped synchronously if the async
/// operation future is aborted or dropped during runtime shutdown before reaching Stage 5.
struct CancelOnDrop(Option<Arc<AtomicBool>>);

impl CancelOnDrop {
    fn new(flag: Arc<AtomicBool>) -> Self {
        Self(Some(flag))
    }

    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(flag) = self.0.take() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

/// Validated multi-source installer plan and verified Host mirror agent path.
pub(super) struct PreparedInstallerPlan {
    injector_plan: InjectorPlan,
    host_agent_jar: PathBuf,
}

/// Validates installer static-forwarding sources and bundled `mcloader-injector-agent.jar`
/// integrity on a blocking thread before performing any network or disk work.
pub(super) async fn prepare_installer_plan(
    downloader: &Downloader,
    backend_config: &crate::config::BackendConfig,
) -> Result<PreparedInstallerPlan> {
    let injector_plan = InjectorPlan::from_sources(downloader.sources(), downloader.options())?;
    let artifacts_dir = backend_config.artifacts_dir.clone();
    let daemon_executable = backend_config.daemon_executable.clone();
    let host_agent_jar = tokio::task::spawn_blocking(move || {
        crate::artifacts::loader_injector_agent(
            artifacts_dir.as_deref(),
            daemon_executable.as_deref(),
        )
    })
    .await??;
    Ok(PreparedInstallerPlan {
        injector_plan,
        host_agent_jar,
    })
}

/// Resolves a fixed canonical loader version for `minecraft_version` without writing to disk
/// (reused by `server.new` preparation after [`prepare_installer_plan`] succeeds).
pub(super) async fn prepare_for_new<E, F>(
    downloader: &Downloader,
    minecraft_version: &str,
    request: &LoaderRequest,
    sender: &StreamSender<E>,
    map_event: F,
) -> Result<PreparedLoader>
where
    E: Send + 'static,
    F: Fn(AddLoaderEvent) -> Option<E> + Send + Sync + Clone + 'static,
{
    send_mapped(
        sender,
        &map_event,
        AddLoaderEvent::Stage {
            stage: AddLoaderStage::Resolve,
            message: format!(
                "Resolving {} installer for Minecraft {minecraft_version}...",
                request.family
            ),
        },
    )
    .await?;

    let (updates, mut receiver) = tokio::sync::watch::channel::<Option<ProgressUpdate>>(None);
    let checkpoint = sender.clone();
    let observe = move |event: download::Event<'_>| {
        checkpoint.checkpoint()?;
        updates.send_replace(Some(map_download_event(
            event,
            "Resolving installer metadata",
        )));
        Ok(())
    };
    let release = drive_with_progress(
        sender,
        &map_event,
        AddLoaderStage::Resolve,
        &mut receiver,
        loader::resolve_with_progress(
            downloader,
            request.family,
            minecraft_version,
            request.version.as_deref(),
            &observe,
        ),
    )
    .await?;

    Ok(PreparedLoader {
        family: release.kind(),
        loader_version: release.loader_version().to_owned(),
    })
}

/// Executes the complete 6-stage loader installation pipeline onto an existing Vanilla
/// server directory, forwarding progress, notices, and live installer activities through `map_event`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn install_on_existing_server<E, F>(
    path: PathBuf,
    family: InstallerKind,
    loader_version: Option<String>,
    force: bool,
    downloader: &Downloader,
    prepared_plan: Option<PreparedInstallerPlan>,
    backend_config: Arc<crate::config::BackendConfig>,
    sender: &StreamSender<E>,
    map_event: F,
) -> Result<ServerInfo>
where
    E: Send + 'static,
    F: Fn(AddLoaderEvent) -> Option<E> + Send + Sync + Clone + 'static,
{
    // Stage 1: strictly read-only preflight (zero disk writes unless recovering a pending journal).
    send_mapped(
        sender,
        &map_event,
        AddLoaderEvent::Stage {
            stage: AddLoaderStage::Preflight,
            message: "Validating server...".to_owned(),
        },
    )
    .await?;

    let (injector_plan, host_agent_jar, snapshot) = match prepared_plan {
        Some(plan) => {
            let snapshot = tokio::task::spawn_blocking(move || preflight_host(&path)).await??;
            (plan.injector_plan, plan.host_agent_jar, snapshot)
        }
        None => {
            let injector_plan =
                InjectorPlan::from_sources(downloader.sources(), downloader.options())?;
            let artifacts_dir = backend_config.artifacts_dir.clone();
            let daemon_executable = backend_config.daemon_executable.clone();
            let (host_agent_jar, snapshot) =
                tokio::task::spawn_blocking(move || -> Result<(PathBuf, PreflightSnapshot)> {
                    let snapshot = preflight_host(&path)?;
                    let agent = crate::artifacts::loader_injector_agent(
                        artifacts_dir.as_deref(),
                        daemon_executable.as_deref(),
                    )?;
                    Ok((agent, snapshot))
                })
                .await??;
            (injector_plan, host_agent_jar, snapshot)
        }
    };

    let active_sources: Vec<String> = injector_plan
        .source_ids()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let skipped_notice = format_skipped_sources_notice(&injector_plan);

    // Stage 2: resolve fixed InstallerRelease upstream (still zero disk writes).
    send_mapped(
        sender,
        &map_event,
        AddLoaderEvent::Stage {
            stage: AddLoaderStage::Resolve,
            message: format!(
                "Resolving {family} installer for Minecraft {}...",
                snapshot.minecraft_version
            ),
        },
    )
    .await?;

    let release = {
        let (updates, mut receiver) = tokio::sync::watch::channel::<Option<ProgressUpdate>>(None);
        let checkpoint = sender.clone();
        let observe = move |event: download::Event<'_>| {
            checkpoint.checkpoint()?;
            updates.send_replace(Some(map_download_event(
                event,
                "Resolving installer metadata",
            )));
            Ok(())
        };
        drive_with_progress(
            sender,
            &map_event,
            AddLoaderStage::Resolve,
            &mut receiver,
            loader::resolve_with_progress(
                downloader,
                family,
                &snapshot.minecraft_version,
                loader_version.as_deref(),
                &observe,
            ),
        )
        .await?
    };

    // Stage 3: incremental .kacco/.gitignore + isolated staging + installer download + execution.
    sender.checkpoint()?;
    let (staging, mirror_agent) = {
        let root = snapshot.root.clone();
        let wd_rel = snapshot.working_directory_rel.clone();
        tokio::task::spawn_blocking(move || -> Result<(StagingDir, MirrorAgentSpec)> {
            workspace::ensure_gitignore(&root)?;
            let staging = StagingDir::create(&root, &wd_rel)?;
            let agent_jar = staging.stage_agent_jar(&host_agent_jar)?;
            let mirror_agent = injector_plan.into_spec(agent_jar, true);
            Ok((staging, mirror_agent))
        })
        .await??
    };

    let installer_label = format!("{} {} installer", release.kind(), release.loader_version());
    if !release.has_checksum() {
        send_mapped(
            sender,
            &map_event,
            AddLoaderEvent::Notice(format!(
                "Could not fetch SHA-1 checksum for {installer_label} from the configured download sources; continuing without checksum verification."
            )),
        )
        .await?;
    }
    send_mapped(
        sender,
        &map_event,
        AddLoaderEvent::Stage {
            stage: AddLoaderStage::Download,
            message: format!("Downloading {installer_label}..."),
        },
    )
    .await?;

    let installer_jar = staging.installer_jar_path().to_path_buf();
    {
        let (updates, mut receiver) = tokio::sync::watch::channel::<Option<ProgressUpdate>>(None);
        let checkpoint = sender.clone();
        let download_label = format!("Downloading {installer_label}");
        let observe = move |event: download::Event<'_>| {
            checkpoint.checkpoint()?;
            updates.send_replace(Some(map_download_event(event, &download_label)));
            Ok(())
        };
        drive_with_progress(
            sender,
            &map_event,
            AddLoaderStage::Download,
            &mut receiver,
            release.download_to_with_progress(downloader, &installer_jar, &observe),
        )
        .await?;
    }

    if let Some(notice) = skipped_notice {
        send_mapped(sender, &map_event, AddLoaderEvent::Notice(notice)).await?;
    }

    let sources_summary = active_sources.join(" -> ");
    send_mapped(
        sender,
        &map_event,
        AddLoaderEvent::InstallerStarted {
            sources: active_sources.clone(),
        },
    )
    .await?;
    send_mapped(
        sender,
        &map_event,
        AddLoaderEvent::Stage {
            stage: AddLoaderStage::Install,
            message: format!("Running {installer_label} · {sources_summary}..."),
        },
    )
    .await?;

    // Pre-commit cancellation watcher + RAII drop guard: kills the installer process tree
    // immediately on stream disconnect OR when Tokio drops this task during local Ctrl-C shutdown.
    let cancel = Arc::new(AtomicBool::new(false));
    let mut cancel_guard = CancelOnDrop::new(cancel.clone());
    let cancel_watcher = tokio::spawn({
        let sender = sender.clone();
        let cancel = cancel.clone();
        async move {
            sender.closed().await;
            cancel.store(true, Ordering::Relaxed);
        }
    });

    enum StructuredEvent {
        Injector(InjectorEvent),
        Verifying,
    }

    let (structured_tx, mut structured_rx) =
        tokio::sync::mpsc::channel::<StructuredEvent>(INSTALLER_EVENT_CHANNEL_CAPACITY);
    let (stdout_tx, mut stdout_rx) = tokio::sync::watch::channel::<Option<String>>(None);
    let event_forwarder = tokio::spawn({
        let sender = sender.clone();
        let map_event = map_event.clone();
        async move {
            let mut structured_closed = false;
            let mut stdout_closed = false;
            while !structured_closed || !stdout_closed {
                tokio::select! {
                    biased;
                    maybe = structured_rx.recv(), if !structured_closed => {
                        let Some(event) = maybe else {
                            structured_closed = true;
                            continue;
                        };
                        let mapped_event = match event {
                            StructuredEvent::Injector(InjectorEvent::Download {
                                source,
                                url,
                                target,
                            }) => AddLoaderEvent::InstallerActivity(InstallerActivity::Download {
                                source,
                                url,
                                target,
                            }),
                            StructuredEvent::Injector(InjectorEvent::Fallback {
                                from,
                                to,
                                url,
                                target,
                                reason,
                            }) => AddLoaderEvent::InstallerActivity(InstallerActivity::Fallback {
                                from,
                                to,
                                url,
                                target,
                                reason,
                            }),
                            StructuredEvent::Verifying => {
                                // Stop forwarding late stdout lines once Verify begins.
                                stdout_closed = true;
                                AddLoaderEvent::Stage {
                                    stage: AddLoaderStage::Verify,
                                    message: "Verifying staged loader installation...".to_owned(),
                                }
                            }
                        };
                        if send_mapped(&sender, &map_event, mapped_event).await.is_err() {
                            break;
                        }
                    }
                    changed = stdout_rx.changed(), if !stdout_closed => {
                        if changed.is_err() {
                            stdout_closed = true;
                            continue;
                        }
                        let line = stdout_rx.borrow_and_update().clone();
                        if let Some(line) = line
                            && send_mapped(
                                &sender,
                                &map_event,
                                AddLoaderEvent::InstallerActivity(InstallerActivity::Stdout { line }),
                            )
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        }
    });

    let family = release.kind();
    let loader_version = release.loader_version().to_owned();
    let default_java = backend_config.server.java.executable.clone();
    let stage_span = tracing::Span::current();
    let stage_result = tokio::task::spawn_blocking(move || {
        let _entered = stage_span.enter();
        let result = loader_install::stage_and_verify_with_java(
            &snapshot,
            &staging,
            &InstallRequest {
                family,
                loader_version: &loader_version,
                force,
                agent: Some(&mirror_agent),
                round: 1,
                cancel: Some(cancel.as_ref()),
            },
            &default_java,
            &|event| match event {
                // Never block subprocess reader threads on slow remote streams.
                InstallEvent::Injector(injector_event) => {
                    let _ = structured_tx.try_send(StructuredEvent::Injector(injector_event));
                }
                // Latest-only coalescing ensures stdout bursts never starve download/fallback events.
                InstallEvent::StdoutLine(line) => {
                    stdout_tx.send_replace(Some(line));
                }
                // Emitted after the installer process has exited; safe to deliver in order.
                InstallEvent::Verifying => {
                    let _ = structured_tx.blocking_send(StructuredEvent::Verifying);
                }
            },
        );
        drop(structured_tx);
        drop(stdout_tx);
        (snapshot, staging, result)
    })
    .await?;

    cancel_guard.disarm();
    cancel_watcher.abort();
    let _ = event_forwarder.await;
    let (snapshot, staging, staged_result) = stage_result;
    let staged = staged_result
        .map_err(|error| {
            if error
                .chain()
                .any(|cause| cause.downcast_ref::<InstallerFailed>().is_some())
            {
                let label = if active_sources.len() == 1 {
                    format!("download source '{}'", active_sources[0])
                } else {
                    format!("download sources '{}'", active_sources.join(", "))
                };
                error.context(format!("loader installer failed using {label}"))
            } else {
                error
            }
        })
        .map_err(crate::operations::shim::attach_executable_tip)?;

    // Last cancellation check before entering the non-interruptible publication commit window.
    sender.checkpoint()?;
    send_mapped(
        sender,
        &map_event,
        AddLoaderEvent::Stage {
            stage: AddLoaderStage::Publish,
            message: "Publishing loader artifacts and committing configuration...".to_owned(),
        },
    )
    .await?;

    // Stage 5 & 6: exclusive lock commit window + staging cleanup + ServerInfo snapshot.
    // Once entered, stream disconnects are ignored so publication always completes consistently.
    let default_java_executable = backend_config.server.java.executable.clone();
    let server_info = tokio::task::spawn_blocking(move || -> Result<ServerInfo> {
        let lock = config::ServerLock::acquire_write(&snapshot.root)
            .context("server is busy or another operation holds the server lock")?;
        shim::ensure_inactive_readonly(&snapshot.root)?;
        loader_install::publish_locked(
            &snapshot.root,
            &lock,
            &snapshot,
            &staged.verified,
            &staging,
            force,
        )?;
        drop(lock);

        if let Err(error) = staging.cleanup() {
            tracing::warn!(
                %error,
                "loader installation committed, but failed to clean up staging directory"
            );
        }

        // Use inspect() (not load()) so no empty `mods/` directory is eagerly created (D4).
        let server = MinecraftServer::inspect(&snapshot.root)
            .map_err(MinecraftServerError::into_diagnostic)?;
        let mut info = ServerInfo::from_server(&server)?;
        info.start = launch::describe_with_java(&snapshot.root, &default_java_executable)?
            .map(StartCommand::from);
        Ok(info)
    })
    .await??;

    Ok(server_info)
}

fn format_skipped_sources_notice(plan: &InjectorPlan) -> Option<String> {
    let skipped = plan.skipped_sources();
    if skipped.is_empty() {
        return None;
    }
    Some(format!(
        "Skipping dynamic download source(s) ({}) without static URL forwarding for installer internal downloads; using {}.",
        skipped.join(", "),
        plan.source_ids().join(" -> "),
    ))
}

async fn send_mapped<E, F>(
    sender: &StreamSender<E>,
    map_event: &F,
    event: AddLoaderEvent,
) -> Result<()>
where
    E: Send + 'static,
    F: Fn(AddLoaderEvent) -> Option<E>,
{
    if let Some(mapped) = map_event(event) {
        sender.send(mapped).await?;
    }
    Ok(())
}

/// Host-side read-only preflight; recovers an interrupted v1 publication journal if present
/// and immediately aborts without proceeding to installation.
fn preflight_host(path: &Path) -> Result<PreflightSnapshot> {
    let root = fs::canonicalize(path)
        .with_context(|| format!("failed to resolve server directory {path:?}"))?;
    workspace::require_server(&root)?;
    shim::ensure_inactive_readonly(&root)?;
    match loader_install::preflight(&root) {
        Ok(snapshot) => Ok(snapshot),
        Err(error)
            if error
                .chain()
                .any(|cause| cause.downcast_ref::<PendingPublication>().is_some()) =>
        {
            let lock = config::ServerLock::acquire_write(&root)
                .context("cannot acquire server lock to recover interrupted publication")?;
            shim::ensure_inactive_readonly(&root)?;
            config::recover_if_pending(&root, &lock)?;
            bail!(
                "recovered an interrupted previous configuration publication; inspect the server files and retry"
            );
        }
        Err(error) => Err(error),
    }
}

#[derive(Clone)]
enum ProgressUpdate {
    Stage(String),
    Bytes {
        message: String,
        received: u64,
        total: Option<u64>,
    },
}

async fn drive_with_progress<E, F, T, Fut>(
    sender: &StreamSender<E>,
    map_event: &F,
    stage: AddLoaderStage,
    receiver: &mut tokio::sync::watch::Receiver<Option<ProgressUpdate>>,
    work: Fut,
) -> Result<T>
where
    E: Send + 'static,
    F: Fn(AddLoaderEvent) -> Option<E>,
    Fut: std::future::Future<Output = Result<T>>,
{
    tokio::pin!(work);
    let mut watch_closed = false;
    loop {
        tokio::select! {
            result = &mut work => return result,
            _ = sender.closed() => bail!("loader installation cancelled"),
            changed = receiver.changed(), if !watch_closed => {
                if changed.is_err() {
                    watch_closed = true;
                    continue;
                }
                let update = receiver.borrow_and_update().clone();
                if let Some(update) = update {
                    let event = match update {
                        ProgressUpdate::Stage(message) => AddLoaderEvent::Stage { stage, message },
                        ProgressUpdate::Bytes { message, received, total } => {
                            AddLoaderEvent::DownloadProgress {
                                message,
                                received,
                                total,
                            }
                        }
                    };
                    send_mapped(sender, map_event, event).await?;
                }
            }
        }
    }
}

fn map_download_event(event: download::Event<'_>, file_label: &str) -> ProgressUpdate {
    match event {
        download::Event::AttemptStarted { kind, source } => match kind {
            download::RequestKind::Metadata => {
                ProgressUpdate::Stage(format!("Reading loader metadata · {source}"))
            }
            download::RequestKind::File => ProgressUpdate::Bytes {
                message: format!("{file_label} · {source}"),
                received: 0,
                total: None,
            },
        },
        download::Event::Bytes { received, total } => ProgressUpdate::Bytes {
            message: file_label.to_owned(),
            received,
            total,
        },
        download::Event::Verifying => ProgressUpdate::Stage(format!("Verifying {file_label}...")),
        download::Event::AttemptFailed { source, .. } => {
            ProgressUpdate::Stage(format!("Download attempt failed · {source}"))
        }
        download::Event::Completed { .. } => ProgressUpdate::Stage("Download complete".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use kacco_lib::{
        download::DownloadOptions,
        local::{
            loader::LoaderKind,
            mc::server::{
                MinecraftServerMetadata, SERVER_METADATA_VERSION, ServerLoader,
                config::{self, ConfAction, LaunchAction, Publication, ServerLock},
            },
        },
    };

    use super::*;

    fn write_vanilla_server(root: &Path, loader: ServerLoader) {
        fs::write(root.join("server.jar"), b"placeholder-vanilla-jar").unwrap();

        let draft = config::vanilla_server().unwrap();
        let conf = "version = 1\n\n[java]\n\n[jvm]\n[jvm.memory]\n[jvm.gc]\n\n[server]\nnogui = true\n\n[application]\n";
        let metadata = MinecraftServerMetadata {
            version: SERVER_METADATA_VERSION,
            minecraft_version: "1.21.1".to_owned(),
            loader,
        };
        let lock = ServerLock::acquire_write(root).unwrap();
        config::commit(
            root,
            &lock,
            Publication {
                identity: &metadata,
                launch: LaunchAction::Write(&draft.launch),
                conf: ConfAction::Write(conf),
                replace_existing: true,
                recover_pending: false,
            },
        )
        .unwrap();
    }

    #[test]
    fn installer_plan_collects_all_static_sources_and_skips_dynamic_ones() {
        use kacco_lib::download::{
            DownloadSource,
            sources::{MappedSource, OfficialSource, bmclapi},
        };

        let dynamic =
            |id| Arc::new(MappedSource::new(id, vec![]).unwrap()) as Arc<dyn DownloadSource>;
        let official = || Arc::new(OfficialSource::default()) as Arc<dyn DownloadSource>;
        let mirror = || Arc::new(bmclapi().unwrap()) as Arc<dyn DownloadSource>;

        let all_dynamic = Downloader::new(
            vec![dynamic("dyn-a"), dynamic("dyn-b")],
            DownloadOptions::default(),
            "kacco-test/1.0",
        )
        .unwrap();
        let error =
            InjectorPlan::from_sources(all_dynamic.sources(), all_dynamic.options()).unwrap_err();
        assert!(error.to_string().contains("dyn-a, dyn-b"));

        let mixed = Downloader::new(
            vec![dynamic("dyn-a"), mirror(), official()],
            DownloadOptions::default(),
            "kacco-test/1.0",
        )
        .unwrap();
        let plan = InjectorPlan::from_sources(mixed.sources(), mixed.options()).unwrap();
        assert_eq!(plan.source_ids(), vec!["bmclapi", "official"]);
        let notice =
            format_skipped_sources_notice(&plan).expect("skipping a dynamic source emits a notice");
        assert!(notice.contains("dyn-a") && notice.contains("bmclapi -> official"));

        let direct =
            Downloader::new(vec![official()], DownloadOptions::default(), "kacco-test/1.0")
                .unwrap();
        let plan = InjectorPlan::from_sources(direct.sources(), direct.options()).unwrap();
        assert_eq!(plan.source_ids(), vec!["official"]);
        assert!(format_skipped_sources_notice(&plan).is_none());
    }

    #[tokio::test]
    async fn add_loader_rejects_ineligible_running_and_pending_with_expected_disk_state() {
        // 1. Modded server rejected with zero writes (no .gitignore, no loader-install/, no run/).
        let modded = tempfile::tempdir().unwrap();
        write_vanilla_server(
            modded.path(),
            ServerLoader::Known {
                kind: LoaderKind::Fabric,
                version: "0.16.10".into(),
            },
        );
        fs::remove_file(modded.path().join(".kacco/server.lock")).unwrap();
        let test_config = Arc::new(
            crate::config::BackendConfig::default().with_default_user_agent("kacco-test/0.1"),
        );
        let mut stream = crate::config::scope(
            test_config,
            AddLoader::run(AddLoaderInput {
                path: modded.path().to_path_buf(),
                family: InstallerKind::Fabric,
                loader_version: None,
                mirror_overrides: Default::default(),
                force: false,
            }),
        )
        .await
        .unwrap();
        let mut error_message = None;
        while let Some(item) = stream.next().await {
            if let Err(err) = item {
                error_message = Some(format!("{err:#}"));
            }
        }
        let message = error_message.expect("modded server must be rejected");
        assert!(
            message.to_ascii_lowercase().contains("vanilla"),
            "expected vanilla eligibility error before agent check, got: {message}"
        );
        assert!(!modded.path().join(".kacco/server.lock").exists());
        assert!(!modded.path().join(".kacco/.gitignore").exists());
        assert!(!modded.path().join(".kacco/loader-install").exists());
        assert!(!modded.path().join(".kacco/run").exists());

        // 2. Active running.lock rejected with zero loader-install writes.
        let running = tempfile::tempdir().unwrap();
        write_vanilla_server(running.path(), ServerLoader::Vanilla);
        let run_lock = shim::acquire_running_lock(running.path(), true).unwrap();
        assert!(preflight_host(running.path()).is_err());
        drop(run_lock);
        assert!(!running.path().join(".kacco/loader-install").exists());

        // 3. Pending publication journal is recovered and immediately rejected.
        let pending = tempfile::tempdir().unwrap();
        write_vanilla_server(pending.path(), ServerLoader::Vanilla);
        let old_meta = fs::read(pending.path().join(".kacco/server.json")).unwrap();
        let journal = serde_json::json!({
            "version": 1,
            "files": [
                {
                    "target": "metadata",
                    "before": old_meta,
                    "after": b"corrupt-new-meta".to_vec()
                }
            ]
        });
        fs::write(
            pending.path().join(".kacco/launch-publication.json"),
            serde_json::to_vec(&journal).unwrap(),
        )
        .unwrap();
        fs::write(
            pending.path().join(".kacco/server.json"),
            b"corrupt-new-meta",
        )
        .unwrap();
        let err = preflight_host(pending.path()).unwrap_err();
        assert!(
            format!("{err:#}")
                .contains("recovered an interrupted previous configuration publication"),
            "unexpected error: {err:#}"
        );
        assert!(
            !pending
                .path()
                .join(".kacco/launch-publication.json")
                .exists()
        );
        assert_eq!(
            fs::read(pending.path().join(".kacco/server.json")).unwrap(),
            old_meta
        );
    }
}
