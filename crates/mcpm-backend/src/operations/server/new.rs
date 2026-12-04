//! Host-side vanilla or server-core creation followed by the same complete-data setup used by
//! init, with optional immediate mod loader installation via the shared `loader` pipeline.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use mcpm_exec::{
    error::PortableError,
    operation::{Operation, StreamSender, StreamingOutput},
};
use mcpm_lib::{
    download::{
        self, Checksum, ChecksumAlgorithm, DownloadConfig, DownloadRequest, Downloader, core,
        mojang, sources,
    },
    local::{
        codec::Codec,
        loader::impls::paperclip,
        mc::server::{
            MinecraftServerMetadata, SERVER_METADATA_VERSION, ServerLoader, config, launch,
            loader_install::InstallCancelled, properties,
        },
    },
};
use serde::{Deserialize, Serialize};

use super::{
    info::{ServerInfo, StartCommand},
    init::git,
    loader::{
        self, AddLoaderEvent, AddLoaderStage, InstallerActivity, LoaderRequest, PreparedLoader,
    },
};
use crate::workspace::initialize::{self, LocalConfiguration, LocalInitialization};

type Update = (String, Option<(u64, Option<u64>)>);

// Mojang releaseTime for 1.9-pre4: 2016-02-26T15:21:11+00:00, inclusive.
const RCON_PROPERTIES_SINCE: i64 = 1_456_500_071;

pub struct New;
impl Operation for New {
    const ID: &'static str = "server.new";
    type Input = NewInput;
    type Output = StreamingOutput<NewEvent>;

    async fn run(input: NewInput) -> Result<Self::Output> {
        let backend_config = crate::config::current();
        Ok(StreamingOutput::new(move |sender| async move {
            let (config, encoded_download_config, path) = match &input {
                NewInput::Prepare {
                    path,
                    download_config,
                    download_overrides,
                    ..
                } => {
                    let resolved = match download_config {
                        Some(bytes) => DownloadConfig::decode(bytes)?,
                        None => backend_config.download_config(download_overrides)?,
                    };
                    let encoded = resolved.encode()?;
                    (resolved, encoded, path)
                }
                NewInput::Install { prepared, .. } => {
                    let resolved = DownloadConfig::decode(&prepared.download_config)?;
                    (resolved, prepared.download_config.clone(), &prepared.path)
                }
            };
            // Check before constructing any network work; installation checks again after consent.
            target(path)?;
            let downloader = sources::downloader(&config)?;

            match input {
                NewInput::Prepare {
                    path,
                    version,
                    rcon_requested,
                    target: new_target,
                    ..
                } => {
                    let (path, artifact) = match new_target {
                        NewTarget::Vanilla { loader } => {
                            if loader.is_some() {
                                loader::prepare_installer_plan(&downloader).await?;
                            }
                            let (path, release) = {
                                let (updates, mut receiver) =
                                    tokio::sync::watch::channel::<Option<Update>>(None);
                                let checkpoint = sender.clone();
                                let observe = move |update| {
                                    checkpoint.checkpoint()?;
                                    updates.send_replace(Some(update));
                                    Ok(())
                                };
                                drive_progress(
                                    &sender,
                                    &mut receiver,
                                    prepare_vanilla(
                                        path,
                                        &version,
                                        rcon_requested,
                                        &downloader,
                                        &observe,
                                    ),
                                )
                                .await?
                            };
                            let prepared_loader = match loader {
                                Some(request) => Some(
                                    loader::prepare_for_new(
                                        &downloader,
                                        release.id(),
                                        &request,
                                        &sender,
                                        map_loader_event,
                                    )
                                    .await?,
                                ),
                                None => None,
                            };
                            (
                                path,
                                PreparedArtifact::Vanilla {
                                    release: release.encode()?,
                                    loader: prepared_loader,
                                },
                            )
                        }
                        NewTarget::Core(request) => {
                            let (updates, mut receiver) =
                                tokio::sync::watch::channel::<Option<Update>>(None);
                            let checkpoint = sender.clone();
                            let observe = move |update| {
                                checkpoint.checkpoint()?;
                                updates.send_replace(Some(update));
                                Ok(())
                            };
                            drive_progress(
                                &sender,
                                &mut receiver,
                                prepare_core(
                                    path,
                                    &version,
                                    request,
                                    rcon_requested,
                                    &downloader,
                                    &sender,
                                    &observe,
                                ),
                            )
                            .await?
                        }
                    };
                    let prepared = Prepared {
                        path,
                        download_config: encoded_download_config,
                        artifact,
                    };
                    sender.send(NewEvent::Prepared(Box::new(prepared))).await?;
                    Ok(())
                }
                NewInput::Install {
                    prepared,
                    accept_eula,
                    no_git,
                    git,
                    rcon,
                } => {
                    let Prepared {
                        path,
                        download_config: _,
                        artifact,
                    } = prepared;
                    let installed = match artifact {
                        PreparedArtifact::Vanilla { release, loader } => {
                            let prepared_plan = if loader.is_some() {
                                Some(loader::prepare_installer_plan(&downloader).await?)
                            } else {
                                None
                            };
                            let (mut installed, server_root) = {
                                let (updates, mut receiver) =
                                    tokio::sync::watch::channel::<Option<Update>>(None);
                                let checkpoint = sender.clone();
                                let observe = move |update| {
                                    checkpoint.checkpoint()?;
                                    updates.send_replace(Some(update));
                                    Ok(())
                                };
                                drive_progress(
                                    &sender,
                                    &mut receiver,
                                    install_vanilla(
                                        path,
                                        release,
                                        accept_eula,
                                        no_git,
                                        git,
                                        rcon,
                                        &downloader,
                                        backend_config.clone(),
                                        observe,
                                    ),
                                )
                                .await?
                            };

                            if let Some(prepared_loader) = loader {
                                match loader::install_on_existing_server(
                                    server_root,
                                    prepared_loader.family,
                                    Some(prepared_loader.loader_version),
                                    false,
                                    &downloader,
                                    prepared_plan,
                                    backend_config.clone(),
                                    &sender,
                                    map_loader_event,
                                )
                                .await
                                {
                                    Ok(modded_server) => {
                                        installed.server = modded_server;
                                    }
                                    Err(error) => {
                                        if sender.checkpoint().is_err()
                                            || error.chain().any(|cause| {
                                                cause.downcast_ref::<InstallCancelled>().is_some()
                                            })
                                        {
                                            return Err(error);
                                        }
                                        installed.loader_error = Some(PortableError::from(error));
                                    }
                                }
                            }
                            installed
                        }
                        PreparedArtifact::Core {
                            release,
                            rcon_supported,
                            java_major,
                        } => {
                            let (updates, mut receiver) =
                                tokio::sync::watch::channel::<Option<Update>>(None);
                            let checkpoint = sender.clone();
                            let observe = move |update| {
                                checkpoint.checkpoint()?;
                                updates.send_replace(Some(update));
                                Ok(())
                            };
                            drive_progress(
                                &sender,
                                &mut receiver,
                                install_core(
                                    path,
                                    release,
                                    rcon_supported,
                                    java_major,
                                    accept_eula,
                                    no_git,
                                    git,
                                    rcon,
                                    &downloader,
                                    backend_config.clone(),
                                    observe,
                                ),
                            )
                            .await?
                        }
                    };

                    let _ = sender
                        .send(NewEvent::Installed(Box::new(installed)))
                        .await;
                    Ok(())
                }
            }
        }))
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum NewInput {
    /// Validate the directory and resolve fixed artifacts without writing any files.
    Prepare {
        path: PathBuf,
        version: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        download_config: Option<Vec<u8>>,
        #[serde(default)]
        download_overrides: crate::config::DownloadOverrides,
        #[serde(default)]
        rcon_requested: bool,
        #[serde(default)]
        target: NewTarget,
    },
    /// Install precisely the artifact(s) resolved before the frontend asked for consent.
    Install {
        prepared: Prepared,
        accept_eula: bool,
        no_git: bool,
        git: bool,
        rcon: Option<RconOptions>,
    },
}

/// Mutually exclusive creation target: Vanilla (with optional installer-based mod loader) or a
/// standalone server core (Paper / Purpur / Folia / Leaves).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum NewTarget {
    Vanilla {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        loader: Option<LoaderRequest>,
    },
    Core(CoreRequest),
}

impl Default for NewTarget {
    fn default() -> Self {
        Self::Vanilla { loader: None }
    }
}

/// Standalone server core family and optional build number requested for `server.new`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoreRequest {
    pub core: core::CoreKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// Opaque library-owned artifact and the original source configuration, reusable across Hosts.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prepared {
    path: PathBuf,
    download_config: Vec<u8>,
    artifact: PreparedArtifact,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum PreparedArtifact {
    Vanilla {
        release: Vec<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        loader: Option<PreparedLoader>,
    },
    Core {
        release: Vec<u8>,
        rcon_supported: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        java_major: Option<u32>,
    },
}

/// An explicit override or a request to generate a fresh GUID password on the Host.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RconOptions {
    pub port: Option<u16>,
    pub password: Option<String>,
}

impl std::fmt::Debug for RconOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RconOptions")
            .field("port", &self.port)
            .field("password", &self.password.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub enum NewEvent {
    Progress {
        message: String,
        bytes: Option<(u64, Option<u64>)>,
    },
    InstallerActivity(InstallerActivity),
    Notice(String),
    Publishing {
        message: String,
    },
    // Keep frequent progress events small; the final result is allocated only once.
    Installed(Box<Installed>),
    Prepared(Box<Prepared>),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Installed {
    pub server: ServerInfo,
    pub git: Option<git::Outcome>,
    pub java_major: Option<u32>,
    pub rcon: RconStatus,
    /// Present only when an installer-based mod loader was requested, vanilla creation succeeded,
    /// and subsequent loader installation failed (leaving a clean Vanilla server).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader_error: Option<PortableError>,
}

/// Creation result for the requesting frontend; Debug deliberately hides the password.
#[derive(PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RconStatus {
    Created { port: u16, password: String },
    Disabled,
    UnsupportedVersion,
}

impl std::fmt::Debug for RconStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Created { port, .. } => f
                .debug_struct("Created")
                .field("port", port)
                .field("password", &"[redacted]")
                .finish(),
            Self::Disabled => f.write_str("Disabled"),
            Self::UnsupportedVersion => f.write_str("UnsupportedVersion"),
        }
    }
}

fn map_loader_event(event: AddLoaderEvent) -> Option<NewEvent> {
    match event {
        AddLoaderEvent::Stage {
            stage: AddLoaderStage::Publish,
            message,
        } => Some(NewEvent::Publishing { message }),
        AddLoaderEvent::Stage { message, .. } => Some(NewEvent::Progress {
            message,
            bytes: None,
        }),
        AddLoaderEvent::DownloadProgress {
            message,
            received,
            total,
        } => Some(NewEvent::Progress {
            message,
            bytes: Some((received, total)),
        }),
        AddLoaderEvent::InstallerStarted { .. } => None,
        AddLoaderEvent::InstallerActivity(activity) => Some(NewEvent::InstallerActivity(activity)),
        AddLoaderEvent::Notice(notice) => Some(NewEvent::Notice(notice)),
        AddLoaderEvent::Completed(_) => None,
    }
}

async fn drive_progress<T, Fut>(
    sender: &StreamSender<NewEvent>,
    receiver: &mut tokio::sync::watch::Receiver<Option<Update>>,
    work: Fut,
) -> Result<T>
where
    Fut: std::future::Future<Output = Result<T>>,
{
    tokio::pin!(work);
    let mut watch_closed = false;
    loop {
        tokio::select! {
            result = &mut work => return result,
            changed = receiver.changed(), if !watch_closed => {
                if changed.is_err() {
                    watch_closed = true;
                    continue;
                }
                let update = receiver.borrow_and_update().clone();
                if let Some((message, bytes)) = update {
                    sender.send(NewEvent::Progress { message, bytes }).await?;
                }
            }
        }
    }
}

async fn prepare_vanilla(
    path: PathBuf,
    version: &str,
    rcon_requested: bool,
    downloader: &Downloader,
    observe: &(impl Fn(Update) -> Result<()> + ?Sized),
) -> Result<(PathBuf, mojang::ServerRelease)> {
    let (path, _) = target(&path)?;
    observe(("Resolving Minecraft version...".into(), None))?;
    let release = mojang::resolve_server(downloader, version, &|event| {
        observe(download_update(event, "server.jar"))
    })
    .await?;
    validate_rcon(
        release.id(),
        release.release_time().timestamp() >= RCON_PROPERTIES_SINCE,
        rcon_requested,
    )?;
    Ok((path, release))
}

async fn prepare_core(
    path: PathBuf,
    version: &str,
    request: CoreRequest,
    rcon_requested: bool,
    downloader: &Downloader,
    sender: &StreamSender<NewEvent>,
    observe: &(impl Fn(Update) -> Result<()> + ?Sized),
) -> Result<(PathBuf, PreparedArtifact)> {
    let (path, _) = target(&path)?;
    observe((format!("Resolving {} build...", request.core.name()), None))?;
    let release = core::resolve_with_progress(
        downloader,
        request.core,
        Some(version),
        request.version.as_deref(),
        &|event| observe(download_update(event, request.core.name())),
    )
    .await?;
    let (rcon_supported, java_major) =
        match mojang::resolve_server(downloader, release.minecraft_version(), &|event| {
            observe(download_update(event, "Minecraft metadata"))
        })
        .await
        {
            Ok(mojang_release) => (
                mojang_release.release_time().timestamp() >= RCON_PROPERTIES_SINCE,
                mojang_release.java_major(),
            ),
            Err(error) => {
                sender.checkpoint()?;
                tracing::debug!(
                    minecraft_version = release.minecraft_version(),
                    error = %error,
                    "falling back to version-number RCON check after Mojang metadata lookup failed"
                );
                (
                    properties::supports_rcon_properties(release.minecraft_version()),
                    None,
                )
            }
        };
    validate_rcon(release.minecraft_version(), rcon_supported, rcon_requested)?;
    Ok((
        path,
        PreparedArtifact::Core {
            release: release.encode()?,
            rcon_supported,
            java_major,
        },
    ))
}

#[allow(clippy::too_many_arguments)]
async fn install_vanilla(
    prepared_path: PathBuf,
    prepared_release: Vec<u8>,
    accept_eula: bool,
    no_git: bool,
    git: bool,
    rcon: Option<RconOptions>,
    downloader: &Downloader,
    backend_config: std::sync::Arc<crate::config::BackendConfig>,
    observe: impl Fn(Update) -> Result<()> + Send + Sync + 'static,
) -> Result<(Installed, PathBuf)> {
    git::validate_options(git, no_git)?;
    observe(("Checking target directory...".into(), None))?;
    let (path, missing) = target(&prepared_path)?;
    let release = mojang::ServerRelease::decode(&prepared_release)?;
    let rcon_supported = release.release_time().timestamp() >= RCON_PROPERTIES_SINCE;
    validate_rcon(
        release.id(),
        rcon_supported,
        rcon.as_ref()
            .is_some_and(|options| options.port.is_some() || options.password.is_some()),
    )?;
    if missing {
        fs::create_dir(&path).context("failed to create server directory")?;
    }
    let version = release.id().to_owned();
    let java_major = release.java_major();
    let vanilla_jar = backend_config.server.defaults.vanilla_jar.clone();
    release
        .download_to_with_progress(downloader, &path.join(&vanilla_jar), &|event| {
            observe(download_update(event, &vanilla_jar))
        })
        .await
        .with_context(|| {
            format!("server creation failed in {path:?}; inspect the directory before retrying")
        })?;
    let installed = finalize_single_jar_server(
        path.clone(),
        MinecraftServerMetadata {
            version: SERVER_METADATA_VERSION,
            minecraft_version: version,
            loader: ServerLoader::Vanilla,
        },
        &vanilla_jar,
        java_major,
        rcon_supported,
        accept_eula,
        no_git,
        git,
        rcon,
        downloader,
        backend_config,
        observe,
    )
    .await?;
    Ok((installed, path))
}

#[allow(clippy::too_many_arguments)]
async fn install_core(
    prepared_path: PathBuf,
    prepared_release: Vec<u8>,
    rcon_supported: bool,
    java_major: Option<u32>,
    accept_eula: bool,
    no_git: bool,
    git: bool,
    rcon: Option<RconOptions>,
    downloader: &Downloader,
    backend_config: std::sync::Arc<crate::config::BackendConfig>,
    observe: impl Fn(Update) -> Result<()> + Send + Sync + 'static,
) -> Result<Installed> {
    git::validate_options(git, no_git)?;
    observe(("Checking target directory...".into(), None))?;
    let (path, missing) = target(&prepared_path)?;
    let release = core::CoreRelease::decode(&prepared_release)?;
    validate_rcon(
        release.minecraft_version(),
        rcon_supported,
        rcon.as_ref()
            .is_some_and(|options| options.port.is_some() || options.password.is_some()),
    )?;
    if missing {
        fs::create_dir(&path).context("failed to create server directory")?;
    }
    let server_jar = backend_config.server.defaults.vanilla_jar.clone();
    let server_jar_path = path.join(&server_jar);
    release
        .download_to_with_progress(downloader, &server_jar_path, &|event| {
            observe(download_update(event, &server_jar))
        })
        .await
        .with_context(|| {
            format!("server creation failed in {path:?}; inspect the directory before retrying")
        })?;

    observe(("Inspecting Paperclip vanilla patch metadata...".into(), None))?;
    let inspect_jar_path = server_jar_path.clone();
    if let Some(patch_target) = tokio::task::spawn_blocking(move || {
        paperclip::inspect_vanilla_patch_target(&inspect_jar_path)
    })
    .await?
    .with_context(|| {
        format!(
            "{server_jar} was downloaded to {path:?}, but inspecting Paperclip vanilla patch metadata failed"
        )
    })? {
        let cache_rel = patch_target.cache_relative_path.clone();
        prefetch_paperclip_vanilla_cache(
            &path,
            release.minecraft_version(),
            patch_target,
            downloader,
            &observe,
        )
        .await
        .with_context(|| {
            format!(
                "{server_jar} was downloaded to {path:?}, but prefetching Paperclip vanilla cache {cache_rel:?} failed; inspect the directory before retrying"
            )
        })?;
    }

    finalize_single_jar_server(
        path,
        MinecraftServerMetadata {
            version: SERVER_METADATA_VERSION,
            minecraft_version: release.minecraft_version().to_owned(),
            loader: ServerLoader::Known {
                kind: release.kind().into(),
                version: release.build().to_owned(),
            },
        },
        &server_jar,
        java_major,
        rcon_supported,
        accept_eula,
        no_git,
        git,
        rcon,
        downloader,
        backend_config,
        observe,
    )
    .await
}

async fn prefetch_paperclip_vanilla_cache(
    server_root: &Path,
    minecraft_version: &str,
    patch_target: paperclip::VanillaPatchTarget,
    downloader: &Downloader,
    observe: &(impl Fn(Update) -> Result<()> + ?Sized),
) -> Result<()> {
    let request = match core::vanilla_patch_request(downloader, &patch_target)? {
        Some(request) => request,
        None => {
            let mojang_release = mojang::resolve_server(downloader, minecraft_version, &|event| {
                observe(download_update(event, "vanilla cache metadata"))
            })
            .await?;
            let checksum = Checksum::new(ChecksumAlgorithm::Sha256, &patch_target.sha256)?;
            DownloadRequest::new(mojang_release.request().url().clone(), None, vec![checksum])?
        }
    };
    let destination = server_root.join(&patch_target.cache_relative_path);
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create Paperclip cache directory {parent:?}"))?;
    }
    let cache_label = patch_target
        .cache_relative_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("vanilla cache");
    downloader
        .download_to_with_progress(&request, &destination, &|event| {
            observe(download_update(event, cache_label))
        })
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn finalize_single_jar_server(
    path: PathBuf,
    metadata: MinecraftServerMetadata,
    server_jar: &str,
    java_major: Option<u32>,
    rcon_supported: bool,
    accept_eula: bool,
    no_git: bool,
    git: bool,
    rcon: Option<RconOptions>,
    downloader: &Downloader,
    backend_config: std::sync::Arc<crate::config::BackendConfig>,
    observe: impl Fn(Update) -> Result<()> + Send + Sync + 'static,
) -> Result<Installed> {
    observe(("Writing server configuration...".into(), None))?;
    let mut eula = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path.join("eula.txt"))
        .with_context(|| format!("{server_jar} was downloaded, but creating eula.txt failed"))?;
    writeln!(
        eula,
        "# {}\neula={}",
        downloader.official().eula_url,
        accept_eula
    )
    .with_context(|| format!("{server_jar} was downloaded, but writing eula.txt failed"))?;
    let rcon_status = if !rcon_supported {
        RconStatus::UnsupportedVersion
    } else if let Some(options) = rcon {
        let port = options.port.unwrap_or(backend_config.server.rcon.port);
        let password = options
            .password
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        properties::create_rcon(&path.join("server.properties"), port, &password).with_context(
            || {
                format!(
                    "{server_jar} and eula.txt were written, but creating RCON server.properties failed"
                )
            },
        )?;
        RconStatus::Created { port, password }
    } else {
        RconStatus::Disabled
    };
    let custom_template = backend_config.load_custom_conf_template()?;
    let template_options = config::TemplateOptions {
        custom_template: custom_template.as_deref(),
        restart_on: Some(&backend_config.server.restart.default_on),
    };
    let draft = config::vanilla_server_with_defaults(
        server_jar,
        backend_config.server.defaults.nogui,
        &template_options,
    )?;
    let final_path = path.clone();
    let init_config = backend_config.clone();
    let initialized = tokio::task::spawn_blocking(move || {
        initialize::initialize_local(
            LocalInitialization {
                path,
                metadata,
                force: false,
                local: Some(&LocalConfiguration {
                    configuration: Some(draft),
                    replace_conf: false,
                    conf_overrides: Default::default(),
                    preserve_conf: false,
                }),
                config: &init_config,
            },
            || observe(("Initializing Local workspace...".into(), None)),
            |_| observe(("Initializing Local workspace...".into(), None)),
            |_| Ok(()),
            |path| {
                if no_git {
                    Ok(None)
                } else {
                    git::ensure_repository(path, git).map(Some)
                }
            },
        )
    })
    .await?
    .with_context(|| {
        format!(
            "{server_jar} and eula.txt were written to {final_path:?}, but workspace initialization failed; inspect completed files before retrying"
        )
    })?;
    let mut server = ServerInfo::from_server(&initialized.server)?;
    server.start =
        launch::describe_with_java(&final_path, &backend_config.server.java.executable)?
            .map(StartCommand::from);
    Ok(Installed {
        server,
        git: initialized.git,
        java_major,
        rcon: rcon_status,
        loader_error: None,
    })
}

fn validate_rcon(version: &str, rcon_supported: bool, explicitly_requested: bool) -> Result<()> {
    ensure!(
        !explicitly_requested || rcon_supported,
        "--rcon-port and --rcon-password require a release at or after 1.9-pre4; Minecraft {version:?} was released earlier",
    );
    Ok(())
}

fn target(path: &Path) -> Result<(PathBuf, bool)> {
    let path: PathBuf = std::path::absolute(path)
        .context("failed to resolve server directory")?
        .components()
        .collect();
    match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            ensure!(
                !metadata.file_type().is_symlink(),
                "server directory must not be a symbolic link: {path:?}"
            );
            ensure!(
                metadata.is_dir(),
                "server target is not a directory: {path:?}"
            );
            ensure!(
                fs::read_dir(&path)?.next().transpose()?.is_none(),
                "server directory is not empty: {path:?}"
            );
            Ok((fs::canonicalize(path)?, false))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let parent = path
                .parent()
                .context("server target has no parent directory")?;
            let parent =
                fs::canonicalize(parent).context("server parent directory must already exist")?;
            ensure!(
                parent.is_dir(),
                "server parent is not a directory: {parent:?}"
            );
            Ok((
                parent.join(
                    path.file_name()
                        .context("server target must name a directory")?,
                ),
                true,
            ))
        }
        Err(error) => Err(error).context("failed to inspect server target"),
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
