//! Sole TOML codec, validation, import classification and recoverable local configuration publication.

use crate::local::{
    java::command,
    mc::server::{
        MinecraftServerError, MinecraftServerMetadata, SERVER_METADATA_VERSION, metadata,
    },
};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

mod types;
pub use types::*;
mod application;
pub use application::ArgumentPort;
pub(super) use application::argument_port;
mod authlib_injector;
pub use authlib_injector::{AuthlibInjector, FeatureOption};
pub(crate) mod tuning;
pub(crate) use crate::local::managed::jvm::{nonempty, validate_arguments};
pub use crate::local::managed::process::{ConfigurationRevision, ConfiguredPort};
pub use tuning::{JvmOptionSource, JvmOverrideWarning, detect_jvm_overrides};
mod import;
pub use import::{
    ConfigurationDraft, ImportedSetting, ImportedValue, OverwritePolicy, commit_import,
    commit_import_with_template, draft,
};
pub mod edit;
pub mod schema;
mod generate;
mod template;
pub use generate::{vanilla_server, vanilla_server_with_defaults};
pub use template::TemplateOptions;
pub use crate::local::managed::overrides::ConfigurationShortcut;
/// Launch-only overrides validated against [`ServerConfig`].
pub type ConfigurationOverrides =
    crate::local::managed::overrides::ConfigurationOverrides<ServerConfig>;
mod publication;
pub use publication::{
    ConfAction, LaunchAction, PendingPublication, Publication, PublicationRecoveryError, Published,
    ServerLock, commit, recover_if_pending,
};

/// Canonical `<root>/conf.toml` path for a Minecraft server workspace.
pub fn conf_path(root: &Path) -> PathBuf {
    root.join("conf.toml")
}

/// Canonical `<root>/launch.toml` path for a Minecraft server workspace.
pub fn launch_path(root: &Path) -> PathBuf {
    root.join("launch.toml")
}

/// Local configuration file presence for informational views; no Java probe or legacy migration.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct ConfigurationFiles {
    pub launch: bool,
    pub conf: bool,
}

pub fn configuration_files(root: &Path) -> Result<ConfigurationFiles> {
    Ok(ConfigurationFiles {
        launch: launch_path(root)
            .try_exists()
            .context("failed to inspect launch.toml")?,
        conf: conf_path(root)
            .try_exists()
            .context("failed to inspect conf.toml")?,
    })
}

/// Single-read validated server configuration snapshot with exact content hashes.
pub struct ServerConfigSnapshot {
    pub metadata: MinecraftServerMetadata,
    pub launch: LaunchConfig,
    pub conf: ServerConfig,
    pub revision: ConfigurationRevision,
    pub conf_hash: String,
}

/// Reads `.mcpm/server.json`, `launch.toml`, and `conf.toml` once each while the caller holds
/// [`ServerLock`], validating current metadata, both TOML files, and cross-file constraints,
/// while computing BLAKE3 hashes from the exact bytes read.
pub fn read_snapshot_locked(
    root: &Path,
    lock: &ServerLock,
    overrides: &ConfigurationOverrides,
) -> Result<ServerConfigSnapshot> {
    lock.ensure_held_for(root, "reading server configuration snapshot")?;
    ServerLock::require_clean(root)?;
    let manifest = crate::config::layout::current().meta_path(root, "server.json");
    let metadata_bytes = fs::read(&manifest).map_err(|source| {
        MinecraftServerError::ReadMetadata {
            path: manifest.clone(),
            source,
        }
        .into_diagnostic()
    })?;
    let metadata_hash = blake3::hash(&metadata_bytes).to_hex().to_string();
    let decoded = metadata::decode(&manifest, &metadata_bytes)
        .map_err(MinecraftServerError::into_diagnostic)?;
    if decoded.source_version != SERVER_METADATA_VERSION {
        return Err(MinecraftServerError::UpgradeRequired {
            path: manifest,
            version: decoded.source_version,
        }
        .into_diagnostic());
    }
    let launch_bytes = fs::read(launch_path(root)).context(
        "failed to read server-root launch.toml; use init --entry or import a start script first",
    )?;
    let launch_hash = blake3::hash(&launch_bytes).to_hex().to_string();
    let launch_text = std::str::from_utf8(&launch_bytes).context("launch.toml is not UTF-8")?;
    let launch = decode_launch(launch_text)?;
    let conf_bytes = fs::read(conf_path(root)).context("failed to read server-root conf.toml")?;
    let conf_hash = blake3::hash(&conf_bytes).to_hex().to_string();
    let conf_text = std::str::from_utf8(&conf_bytes).context("conf.toml is not UTF-8")?;
    let conf = decode_conf_with_overrides(conf_text, overrides)?;
    validate_pair(&launch, &conf)?;
    Ok(ServerConfigSnapshot {
        metadata: decoded.metadata,
        launch,
        conf,
        revision: ConfigurationRevision {
            metadata_hash,
            launch_hash,
        },
        conf_hash,
    })
}

/// Reads the current registration and launch content revision under a shared server lock.
pub fn read_revision(root: &Path) -> Result<ConfigurationRevision> {
    let lock = ServerLock::acquire_read(root)?;
    read_revision_locked(root, &lock)
}

/// Reads only `process.workingDirectory` from `launch.toml` when present, validating schema
/// version and `process.workingDirectory` through the sole [`LaunchConfig`] codec without
/// exposing an unvalidated [`LaunchConfig`] or failing on unrelated JVM/entry validation rules.
pub fn read_working_directory(root: &Path) -> Result<Option<String>> {
    let Some(text) = crate::local::managed::toml_editor::file::read_optional_toml(
        &launch_path(root),
        "launch.toml",
    )? else {
        return Ok(None);
    };
    let config = decode_launch_unvalidated(&text)?;
    config
        .process
        .validate("server")
        .context("invalid launch.toml")?;
    Ok(config.process.working_directory)
}

/// Deterministically reads a cold-state Minecraft server's configured game port under a shared
/// [`ServerLock`], consulting `launch.toml` / `conf.toml` CLI options first and falling back to
/// `<workingDirectory>/server.properties` `server-port` without guessing defaults.
pub fn read_configured_port(root: &Path) -> Result<ConfiguredPort> {
    let root = fs::canonicalize(root).context("failed to resolve server directory")?;
    let _lock = ServerLock::acquire_read(&root)?;
    let (launch, conf) = read(&root, &ConfigurationOverrides::default())?;
    match argument_port(
        &launch.application.extra_arguments,
        conf.server.port,
        &conf.application.extra_arguments,
    ) {
        ArgumentPort::Specified(port) => Ok(ConfiguredPort::Port(port)),
        ArgumentPort::Unknown => Ok(ConfiguredPort::Unknown),
        ArgumentPort::NotSpecified => {
            let properties_path =
                crate::local::mc::server::properties::properties_path_from_launch(
                    &root,
                    Some(&launch),
                )?;
            let Some(properties) =
                crate::local::mc::server::properties::Properties::read_selected(
                    &properties_path,
                    &["server-port"],
                )?
            else {
                return Ok(ConfiguredPort::Missing);
            };
            match properties.server_port()? {
                crate::local::mc::server::properties::PortField::Valid(port) => {
                    Ok(ConfiguredPort::Port(port))
                }
                crate::local::mc::server::properties::PortField::Missing
                | crate::local::mc::server::properties::PortField::Empty => {
                    Ok(ConfiguredPort::Missing)
                }
                crate::local::mc::server::properties::PortField::Invalid { .. } => {
                    Ok(ConfiguredPort::Unknown)
                }
            }
        }
    }
}

/// Reads raw registration and launch hashes while the caller holds [`ServerLock`].
pub fn read_revision_locked(root: &Path, lock: &ServerLock) -> Result<ConfigurationRevision> {
    lock.ensure_held_for(root, "reading server configuration revision")?;
    ServerLock::require_clean(root)?;
    let manifest = crate::config::layout::current().meta_path(root, "server.json");
    let metadata = fs::read(&manifest)
        .with_context(|| format!("failed to read server registration {manifest:?}"))?;
    let launch = fs::read(launch_path(root)).context(
        "failed to read server-root launch.toml; use init --entry or import a start script first",
    )?;
    Ok(ConfigurationRevision {
        metadata_hash: blake3::hash(&metadata).to_hex().to_string(),
        launch_hash: blake3::hash(&launch).to_hex().to_string(),
    })
}

/// Typed launch data and the exact document revision; no user tuning is loaded.
pub(crate) struct LaunchSnapshot {
    pub(crate) configuration: LaunchConfig,
    pub(crate) revision: blake3::Hash,
}

/// Reads only launch.toml while the caller holds the configuration lock.
pub(crate) fn read_launch(root: &Path) -> Result<Option<LaunchSnapshot>> {
    Ok(
        read_launch_document(root)?.map(|(bytes, configuration)| LaunchSnapshot {
            configuration,
            revision: blake3::hash(&bytes),
        }),
    )
}

fn read_launch_document(root: &Path) -> Result<Option<(Vec<u8>, LaunchConfig)>> {
    let path = launch_path(root);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            match fs::symlink_metadata(&path) {
                Err(missing) if missing.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(other) => return Err(other).context("failed to inspect launch.toml"),
                Ok(_) => return Err(error).context("failed to read existing launch.toml"),
            }
        }
        Err(error) => return Err(error).context("failed to read launch.toml"),
    };
    let text = std::str::from_utf8(&bytes).context("launch.toml is not UTF-8")?;
    let configuration = decode_launch(text)?;
    Ok(Some((bytes, configuration)))
}

/// Reads a consistent pair while the caller owns the backend configuration lock.
pub(crate) fn read(
    root: &Path,
    overrides: &ConfigurationOverrides,
) -> Result<(LaunchConfig, ServerConfig)> {
    let launch = decode_launch(&fs::read_to_string(launch_path(root)).context(
        "failed to read server-root launch.toml; use init --entry or import a start script first",
    )?)?;
    let conf = decode_conf_with_overrides(
        &fs::read_to_string(conf_path(root)).context("failed to read server-root conf.toml")?,
        overrides,
    )?;
    validate_pair(&launch, &conf)?;
    Ok((launch, conf))
}

fn ensure_launch_version(version: u32) -> Result<()> {
    ensure!(version == 1, "unsupported launch.toml version {version}");
    Ok(())
}

fn decode_launch_raw(text: &str) -> Result<LaunchConfig> {
    toml::from_str(text).context("invalid launch.toml")
}

fn decode_launch_unvalidated(text: &str) -> Result<LaunchConfig> {
    let value = decode_launch_raw(text)?;
    ensure_launch_version(value.version).context("invalid launch.toml")?;
    Ok(value)
}

/// Decodes and validates fixed launch structure; no filesystem or Java execution.
pub fn decode_launch(text: &str) -> Result<LaunchConfig> {
    let value = decode_launch_raw(text)?;
    value.validate().context("invalid launch.toml")?;
    Ok(value)
}

/// Decodes and validates user settings; comments never become settings.
pub fn decode_conf(text: &str) -> Result<ServerConfig> {
    decode_conf_with_defaults(text, &crate::local::managed::process::RestartDefaultsConfig::default())
}

fn decode_conf_raw(text: &str) -> Result<ServerConfig> {
    toml::from_str(text).context("invalid conf.toml")
}

/// Decodes and validates user settings using Host-configured auto-restart defaults.
pub fn decode_conf_with_defaults(
    text: &str,
    restart_defaults: &crate::local::managed::process::RestartDefaultsConfig,
) -> Result<ServerConfig> {
    let value = decode_conf_raw(text)?;
    value
        .validate_with_defaults(restart_defaults)
        .context("invalid conf.toml")?;
    Ok(value)
}

/// Applies launch-only changes before validating the effective configuration.
pub fn decode_conf_with_overrides(
    text: &str,
    overrides: &ConfigurationOverrides,
) -> Result<ServerConfig> {
    let mut value = decode_conf_raw(text)?;
    overrides.apply(&mut value)?;
    value.validate().context("invalid conf.toml")?;
    Ok(value)
}

impl LaunchConfig {
    pub fn validate(&self) -> Result<()> {
        ensure_launch_version(self.version)?;
        self.entry.validate()?;
        self.process.validate("server")?;
        command::validate_jvm(&self.jvm.extra_arguments)?;
        ensure!(
            self.jvm
                .extra_arguments
                .iter()
                .any(|argument| argument == "--disable-@files")
                || !self
                    .entry
                    .arguments()
                    .iter()
                    .any(|argument| argument.starts_with('@')),
            "live Java @argument files are forbidden in the configured entry"
        );
        validate_arguments(&self.application.extra_arguments)?;
        Ok(())
    }

    pub(crate) fn encode(&self) -> Result<String> {
        self.validate()?;
        toml::to_string_pretty(self).context("failed to encode launch.toml")
    }
}

impl ServerConfig {
    pub fn validate(&self) -> Result<()> {
        self.validate_with_defaults(
            &crate::local::managed::process::RestartDefaultsConfig::default(),
        )
    }

    /// Validates user settings against Host-configured auto-restart defaults.
    pub fn validate_with_defaults(
        &self,
        restart_defaults: &crate::local::managed::process::RestartDefaultsConfig,
    ) -> Result<()> {
        tuning::validate(self)?;
        if let Some(auth) = &self.authlib_injector {
            auth.validate()?;
            auth.validate_properties(&self.jvm.extra_arguments)?;
        }
        self.restart_on.validate_with_defaults(restart_defaults)?;
        Ok(())
    }
    pub(crate) fn jvm_arguments(&self) -> Result<Vec<String>> {
        tuning::generate(self)
    }

    pub(crate) fn server_arguments(&self) -> Vec<String> {
        let mut result = Vec::new();
        if self.server.nogui == Some(true) {
            result.push("nogui".into());
        }
        if let Some(port) = self.server.port {
            result.extend(["--port".into(), port.to_string()]);
        }
        if let Some(world) = &self.server.world {
            result.extend(["--world".into(), world.clone()]);
        }
        result
    }
}

/// Checks cross-file constraints; callers must validate `launch` and `conf` individually first.
pub fn validate_pair(launch: &LaunchConfig, conf: &ServerConfig) -> Result<()> {
    if let Some(auth) = &conf.authlib_injector {
        auth.validate_properties(&launch.jvm.extra_arguments)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
