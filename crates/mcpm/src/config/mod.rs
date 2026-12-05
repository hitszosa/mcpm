//! Frontend configuration root discovery, legacy v1 migration, and modular TOML loading.
//!
//! Only this entrypoint module knows about `~/.mcpm/` (or `$MCPM_CONFIG_DIR`); libraries
//! (`kacco-lib`, `kacco-exec`, `kacco`) receive decoded config structs from here and never
//! proactively read default config paths from disk.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use anyhow::{Context, Result};
use kacco::config::BackendConfig;
use kacco_exec::service::LinkConfig;
use kacco_lib::local::mc::client::ClientConfig;

mod cli;
pub(crate) use cli::CliConfig;
mod migration;
mod server;
pub(crate) use server::FrontendServerConfig;
mod sources;
pub(crate) use sources::FrontendSourcesConfig;

static FRONTEND: OnceLock<FrontendConfig> = OnceLock::new();
static LOCAL_BACKEND_INITIALIZED: OnceLock<()> = OnceLock::new();

/// Complete Local/Frontend configuration assembled from `~/.mcpm/frontend/*.toml`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct FrontendConfig {
    pub(crate) cli: CliConfig,
    pub(crate) link: LinkConfig,
    pub(crate) sources: FrontendSourcesConfig,
    pub(crate) server: FrontendServerConfig,
    pub(crate) client: ClientConfig,
}

impl FrontendConfig {
    /// Loads all `frontend/*.toml` files from an explicit directory.
    /// Absent files fall back to built-in defaults; malformed or unreadable files fail with context.
    pub(crate) fn load_dir(dir: &Path) -> Result<Self> {
        let cli = match read_optional_file(&dir.join("cli.toml"))? {
            Some(text) => CliConfig::from_toml_str(&text)
                .with_context(|| format!("failed to parse {:?}", dir.join("cli.toml")))?,
            None => CliConfig::default(),
        };
        let link = match read_optional_file(&dir.join("link.toml"))? {
            Some(text) => LinkConfig::from_toml_str(&text)
                .with_context(|| format!("failed to parse {:?}", dir.join("link.toml")))?,
            None => LinkConfig::default(),
        };
        let sources = match read_optional_file(&dir.join("sources.toml"))? {
            Some(text) => FrontendSourcesConfig::from_toml_str(&text)
                .with_context(|| format!("failed to parse {:?}", dir.join("sources.toml")))?,
            None => FrontendSourcesConfig::default(),
        };
        let server = match read_optional_file(&dir.join("server.toml"))? {
            Some(text) => FrontendServerConfig::from_toml_str(&text)
                .with_context(|| format!("failed to parse {:?}", dir.join("server.toml")))?,
            None => FrontendServerConfig::default(),
        };
        let client = match read_optional_file(&dir.join("client.toml"))? {
            Some(text) => ClientConfig::from_toml_str(&text)
                .with_context(|| format!("failed to parse {:?}", dir.join("client.toml")))?,
            None => ClientConfig::default(),
        };
        Ok(Self {
            cli,
            link,
            sources,
            server,
            client,
        })
    }
}

/// Caller-defined default HTTP User-Agent for `mcpm` when `download.toml` leaves it unset.
pub(crate) fn default_user_agent() -> &'static str {
    concat!(
        "mcpm/",
        env!("CARGO_PKG_VERSION"),
        " (+",
        env!("CARGO_PKG_REPOSITORY"),
        ")"
    )
}

/// Resolves the root mcpm configuration directory (`$MCPM_CONFIG_DIR` or `~/.mcpm`).
pub(crate) fn root_dir() -> Result<PathBuf> {
    if let Some(dir) = env::var_os("MCPM_CONFIG_DIR")
        && !dir.is_empty()
    {
        return Ok(PathBuf::from(dir));
    }
    dirs::home_dir()
        .map(|home| home.join(".mcpm"))
        .context("cannot locate the user home directory")
}

pub(crate) fn frontend_dir(root: &Path) -> PathBuf {
    root.join("frontend")
}

pub(crate) fn theme_dir(root: &Path) -> PathBuf {
    frontend_dir(root).join("theme")
}

pub(crate) fn backend_dir(root: &Path) -> PathBuf {
    root.join("backend")
}

/// Runs legacy v1 migration if needed and loads all frontend configurations once at startup.
pub(crate) fn init() -> Result<&'static FrontendConfig> {
    let root = root_dir()?;
    migration::migrate_v1_if_needed(&root)?;
    let loaded = FrontendConfig::load_dir(&frontend_dir(&root))?;
    let _ = FRONTEND.set(loaded);
    Ok(get())
}

pub(crate) fn get() -> &'static FrontendConfig {
    FRONTEND.get_or_init(FrontendConfig::default)
}

/// Loads local Host `backend/*.toml` and installs it into `kacco` once per process.
/// Only invoked for local execution so remote `--ssh` calls remain isolated from local Host files.
pub(crate) fn ensure_local_backend_initialized() -> Result<()> {
    if LOCAL_BACKEND_INITIALIZED.get().is_some() {
        return Ok(());
    }
    let root = root_dir()?;
    let config =
        BackendConfig::load_dir(&backend_dir(&root))?.with_default_user_agent(default_user_agent());
    let _ = kacco::config::init(config);
    let _ = LOCAL_BACKEND_INITIALIZED.set(());
    Ok(())
}

fn read_optional_file(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("failed to read {path:?}")),
    }
}
