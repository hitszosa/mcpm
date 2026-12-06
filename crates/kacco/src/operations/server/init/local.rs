//! Complete-data Local Minecraft Server initialization, independent of recognition and operations.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use kacco_exec::error::CombinedError;
use kacco_lib::local::mc::server::{
    MinecraftServer, MinecraftServerError, MinecraftServerMetadata,
    config::{self, ConfigurationDraft, ConfigurationOverrides, OverwritePolicy, Published},
};

use crate::workspace::{
    Kind, Writer, require_current_server_if_registered, require_init_kind,
};

/// All identity and configuration decisions are supplied by the caller.
pub(crate) struct LocalInitialization<'a> {
    pub path: PathBuf,
    pub metadata: MinecraftServerMetadata,
    pub force: bool,
    pub local: Option<&'a LocalConfiguration>,
    pub config: &'a crate::config::BackendConfig,
}

/// None is an explicit registration-only request, not an instruction to infer an entry.
pub(crate) struct LocalConfiguration {
    pub configuration: Option<ConfigurationDraft>,
    pub replace_conf: bool,
    pub conf_overrides: ConfigurationOverrides,
    pub preserve_conf: bool,
}

pub(crate) enum Phase {
    Validating,
    Writing,
}

pub(crate) struct LocalInitialized<G> {
    pub server: MinecraftServer,
    pub git: G,
    pub publication: Option<Published>,
}

/// Owns the shared server write workflow. Runs caller-provided precommit work and Git setup
/// under the writer lease before publishing registration.
pub(crate) fn initialize_local<G>(
    input: LocalInitialization<'_>,
    checkpoint: impl Fn() -> Result<()>,
    phase: impl Fn(Phase) -> Result<()>,
    before_commit: impl FnOnce(&Path) -> Result<()>,
    prepare_git: impl FnOnce(&Path) -> Result<G>,
) -> Result<LocalInitialized<G>> {
    checkpoint()?;
    phase(Phase::Validating)?;
    require_init_kind(&input.path, Kind::Server)?;
    require_current_server_if_registered(&input.path)?;
    require_replaceable_registration(&input.path, input.force)?;
    checkpoint()?;
    phase(Phase::Writing)?;
    checkpoint()?;
    let writer = Writer::acquire_unprepared(&input.path)?;
    let precommit = || {
        require_init_kind(&input.path, Kind::Server)?;
        require_current_server_if_registered(&input.path)?;
        require_replaceable_registration(&input.path, input.force)?;
        before_commit(&input.path)
    };
    if let Err(error) = precommit() {
        return match writer.discard_unpublished_directory() {
            Ok(()) => Err(error),
            Err(cleanup) => Err(CombinedError::new(error, cleanup).into()),
        };
    }
    writer.ensure_gitignore()?;
    let git = prepare_git(&input.path)?;
    let custom_template = input.config.load_custom_conf_template()?;
    let template_options = config::TemplateOptions {
        custom_template: custom_template.as_deref(),
        restart_on: Some(&input.config.server.restart.default_on),
    };
    let publication = input
        .local
        .map(|local| {
            config::commit_import_with_template(
                &input.path,
                writer.lock(),
                &input.metadata,
                local.configuration.as_ref(),
                &local.conf_overrides,
                OverwritePolicy {
                    replace_registration: input.force,
                    replace_conf: local.replace_conf,
                    preserve_conf_with_overrides: local.preserve_conf,
                },
                &template_options,
            )
        })
        .transpose()?;
    let server = if let Some(publication) = &publication {
        publication.server.clone()
    } else {
        MinecraftServer::save_locked(input.path, input.metadata, writer.lock(), input.force)
            .map_err(MinecraftServerError::into_diagnostic)?
    };
    writer.mark_server().context(
        "Local server registration/configuration was written, but publishing workspace manifest failed; inspect the completed files before retrying",
    )?;
    Ok(LocalInitialized {
        server,
        git,
        publication,
    })
}

fn require_replaceable_registration(root: &Path, force: bool) -> Result<()> {
    let manifest = kacco_lib::config::layout::current().meta_path(root, "server.json");
    match fs::symlink_metadata(&manifest) {
        Ok(metadata) => {
            ensure!(
                force,
                "server configuration already exists at {manifest:?}; use --force to replace it"
            );
            ensure!(
                !metadata.is_dir(),
                "server configuration path is a directory: {manifest:?}"
            );
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("failed to inspect existing server configuration"),
    }
    Ok(())
}
