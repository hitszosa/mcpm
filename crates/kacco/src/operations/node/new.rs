//! Host-side two-phase Velocity proxy node creation (`node.new`): upstream Fill v3 resolution,
//! SHA-256-verified `velocity.jar` download, 2-file atomic publication (`.mcpm/node.json` +
//! `node.toml`), workspace v2 manifest, and optional Git initialization.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use kacco_exec::{
    error::CombinedError,
    operation::{Operation, StreamSender, StreamingOutput},
};
use kacco_lib::{
    download::{self, DownloadConfig, Downloader, velocity},
    local::{
        codec::Codec,
        node::{
            NodeIdentity, NodeMetadata, VELOCITY_JAR,
            config::{self as node_config, NodeConfigAction, NodePublication},
        },
    },
};
use serde::{Deserialize, Serialize};

use super::info::NodeInfo;
use crate::{
    operations::git,
    workspace::{self, Kind, Writer},
};

type Update = (String, Option<(u64, Option<u64>)>);

/// Streaming two-phase Velocity node creation operation (`node.new`).
pub struct New;

impl Operation for New {
    const ID: &'static str = "node.new";
    type Input = NewInput;
    type Output = StreamingOutput<NewEvent>;

    async fn run(input: NewInput) -> Result<Self::Output> {
        let backend_config = crate::config::current();
        Ok(StreamingOutput::new(move |sender| async move {
            let (config, encoded_download_config, path) = match &input {
                NewInput::Prepare {
                    path,
                    mirror_overrides,
                    ..
                } => {
                    let resolved = backend_config.download_config(mirror_overrides)?;
                    let encoded = resolved.encode()?;
                    (resolved, encoded, path)
                }
                NewInput::Install { prepared, .. } => {
                    let mut resolved = DownloadConfig::decode(&prepared.download_config)?;
                    if let Some(default_ua) = &backend_config.default_user_agent {
                        resolved = resolved.with_default_user_agent(default_ua.clone());
                    }
                    (resolved, prepared.download_config.clone(), &prepared.path)
                }
            };
            // Check target directory before any network activity; Install checks again after consent.
            workspace::prepare_empty_directory(path, "node")?;
            let downloader = crate::config::BackendConfig::build_downloader_from_config(&config)?;

            match input {
                NewInput::Prepare {
                    path,
                    version,
                    build,
                    ..
                } => {
                    let (updates, mut receiver) =
                        tokio::sync::watch::channel::<Option<Update>>(None);
                    let checkpoint = sender.clone();
                    let observe = move |update| {
                        checkpoint.checkpoint()?;
                        updates.send_replace(Some(update));
                        Ok(())
                    };
                    let (resolved_path, release) = drive_progress(
                        &sender,
                        &mut receiver,
                        true,
                        prepare_velocity(
                            path,
                            version.as_deref(),
                            build.as_deref(),
                            &downloader,
                            &observe,
                        ),
                    )
                    .await?;
                    let summary = PreparedSummary {
                        path: resolved_path.display().to_string(),
                        velocity_version: release.velocity_version().to_owned(),
                        build: release.build().to_owned(),
                        channel: release.channel().map(str::to_owned),
                        filename: release.filename().to_owned(),
                        target_jar: VELOCITY_JAR.to_owned(),
                        size: release.size(),
                        sha256: release.checksum().value().to_owned(),
                    };
                    let prepared = Prepared {
                        path: resolved_path,
                        download_config: encoded_download_config,
                        release: release.encode()?,
                    };
                    sender
                        .send(NewEvent::Prepared {
                            prepared: Box::new(prepared),
                            summary,
                        })
                        .await?;
                    Ok(())
                }
                NewInput::Install {
                    prepared,
                    no_git,
                    git,
                    full_command,
                } => {
                    let installed = install_velocity(
                        prepared,
                        no_git,
                        git,
                        full_command,
                        &downloader,
                        backend_config,
                        &sender,
                    )
                    .await?;
                    let _ = sender.send(NewEvent::Installed(Box::new(installed))).await;
                    Ok(())
                }
            }
        }))
    }
}

/// Request payload for `node.new`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum NewInput {
    /// Validate the directory and resolve a fixed Velocity release without writing any files.
    Prepare {
        path: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        build: Option<String>,
        #[serde(default)]
        mirror_overrides: crate::config::MirrorOverrides,
    },
    /// Download and install precisely the Velocity artifact resolved during `Prepare`.
    Install {
        prepared: Prepared,
        #[serde(default)]
        no_git: bool,
        #[serde(default)]
        git: bool,
        #[serde(default)]
        full_command: bool,
    },
}

/// Opaque resolved Velocity artifact and download configuration returned by `Prepare`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prepared {
    path: PathBuf,
    download_config: Vec<u8>,
    release: Vec<u8>,
}

/// Read-only display summary of the resolved Velocity release returned by `Prepare`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedSummary {
    pub path: String,
    pub velocity_version: String,
    pub build: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    pub filename: String,
    pub target_jar: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    pub sha256: String,
}

/// Streaming events emitted by `node.new`.
#[derive(Debug, Serialize, Deserialize)]
pub enum NewEvent {
    Progress {
        message: String,
        bytes: Option<(u64, Option<u64>)>,
    },
    Publishing {
        message: String,
    },
    Prepared {
        prepared: Box<Prepared>,
        summary: PreparedSummary,
    },
    Installed(Box<Installed>),
}

/// Final creation outcome returned in [`NewEvent::Installed`].
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Installed {
    pub node: NodeInfo,
    pub git: Option<git::Outcome>,
}

async fn prepare_velocity(
    path: PathBuf,
    version: Option<&str>,
    build: Option<&str>,
    downloader: &Downloader,
    observe: &(impl Fn(Update) -> Result<()> + ?Sized),
) -> Result<(PathBuf, velocity::VelocityRelease)> {
    let (resolved_path, _) = workspace::prepare_empty_directory(&path, "node")?;
    observe(("Resolving Velocity build...".into(), None))?;
    let release = velocity::resolve_with_progress(downloader, version, build, &|event| {
        observe(download_update(event, "Velocity"))
    })
    .await?;
    Ok((resolved_path, release))
}

async fn install_velocity(
    prepared: Prepared,
    no_git: bool,
    git: bool,
    full_command: bool,
    downloader: &Downloader,
    backend_config: std::sync::Arc<crate::config::BackendConfig>,
    sender: &StreamSender<NewEvent>,
) -> Result<Installed> {
    git::validate_options(git, no_git)?;
    let (updates, mut receiver) = tokio::sync::watch::channel::<Option<Update>>(None);
    let checkpoint = sender.clone();
    let observe = move |update| {
        checkpoint.checkpoint()?;
        updates.send_replace(Some(update));
        Ok(())
    };

    let (path, release, writer) = drive_progress(sender, &mut receiver, true, async {
        observe(("Checking target directory...".into(), None))?;
        let (path, missing) = workspace::prepare_empty_directory(&prepared.path, "node")?;
        let release = velocity::VelocityRelease::decode(&prepared.release)?;
        if missing {
            fs::create_dir(&path).context("failed to create node directory")?;
        }
        let writer = Writer::acquire_unprepared(&path)?;
        let download_result = async {
            workspace::require_init_kind(&path, Kind::Node)?;
            release
                .download_to_with_progress(downloader, &path.join(VELOCITY_JAR), &|event| {
                    observe(download_update(event, VELOCITY_JAR))
                })
                .await
                .with_context(|| {
                    format!(
                        "Velocity node creation failed in {path:?}; inspect the directory before retrying"
                    )
                })
        }
        .await;
        if let Err(error) = download_result {
            return match writer.discard_unpublished_directory() {
                Ok(()) => Err(error),
                Err(cleanup) => Err(CombinedError::new(error, cleanup).into()),
            };
        }
        Ok((path, release, writer))
    })
    .await?;

    let _ = sender
        .send(NewEvent::Publishing {
            message: "Writing Velocity node configuration...".into(),
        })
        .await;

    let final_path = path.clone();
    let publish_config = backend_config.clone();
    let (node, git_outcome) = tokio::task::spawn_blocking(move || {
        finalize_velocity_node(
            &path,
            &release,
            writer,
            no_git,
            git,
            full_command,
            &publish_config,
        )
    })
    .await?
    .with_context(|| {
        format!(
            "{VELOCITY_JAR} was written to {final_path:?}, but node workspace initialization failed; inspect completed files before retrying"
        )
    })?;

    Ok(Installed {
        node,
        git: git_outcome,
    })
}

fn finalize_velocity_node(
    path: &Path,
    release: &velocity::VelocityRelease,
    writer: Writer,
    no_git: bool,
    git: bool,
    full_command: bool,
    backend_config: &crate::config::BackendConfig,
) -> Result<(NodeInfo, Option<git::Outcome>)> {
    writer.ensure_gitignore()?;
    let git_outcome = if no_git {
        None
    } else {
        Some(git::ensure_repository(path, git)?)
    };
    let rendered = node_config::default_template(VELOCITY_JAR)?;
    let metadata = NodeMetadata::new(NodeIdentity::Velocity {
        version: release.velocity_version().to_owned(),
        build: Some(release.build().to_owned()),
    });
    let published = node_config::commit(
        path,
        writer.lock(),
        NodePublication {
            identity: &metadata,
            config: NodeConfigAction::Write(&rendered),
            replace_existing: false,
            recover_pending: false,
        },
    )?;
    writer.mark_node().context(
        "Local node registration/configuration was written, but publishing workspace manifest failed; inspect the completed files before retrying",
    )?;
    drop(writer);
    let info = NodeInfo::from_node(&published.node, full_command, backend_config)?;
    Ok((info, git_outcome))
}

async fn drive_progress<T, Fut>(
    sender: &StreamSender<NewEvent>,
    receiver: &mut tokio::sync::watch::Receiver<Option<Update>>,
    cancellable: bool,
    work: Fut,
) -> Result<T>
where
    Fut: std::future::Future<Output = Result<T>>,
{
    tokio::pin!(work);
    let mut watch_closed = false;
    let mut stream_closed = false;
    loop {
        tokio::select! {
            result = &mut work => return result,
            _ = sender.closed(), if cancellable => bail!("Velocity node creation cancelled"),
            changed = receiver.changed(), if !watch_closed => {
                if changed.is_err() {
                    watch_closed = true;
                    continue;
                }
                let update = receiver.borrow_and_update().clone();
                if !stream_closed
                    && let Some((message, bytes)) = update
                    && let Err(error) = sender.send(NewEvent::Progress { message, bytes }).await
                {
                    if cancellable {
                        return Err(error.into());
                    }
                    stream_closed = true;
                }
            }
        }
    }
}

fn download_update(event: download::Event<'_>, artifact: &str) -> Update {
    match event {
        download::Event::AttemptStarted { kind, source } => (
            format!(
                "{} · {source}",
                match kind {
                    download::RequestKind::Metadata => "Reading version metadata".to_owned(),
                    download::RequestKind::File => format!("Downloading {artifact}"),
                }
            ),
            (kind == download::RequestKind::File).then_some((0, None)),
        ),
        download::Event::Bytes { received, total } => {
            (format!("Downloading {artifact}"), Some((received, total)))
        }
        download::Event::Verifying => (format!("Verifying {artifact}..."), None),
        download::Event::AttemptFailed { source, .. } => {
            (format!("Download attempt failed · {source}"), None)
        }
        download::Event::Completed { .. } => ("Download complete".into(), None),
    }
}
