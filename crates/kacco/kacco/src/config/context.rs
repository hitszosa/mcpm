//! Process-wide and task-scoped injection of [`BackendConfig`] for Host operations.

use std::{
    future::Future,
    sync::{Arc, OnceLock},
};

use anyhow::{Result, bail};

use super::BackendConfig;

tokio::task_local! {
    static SCOPED: Arc<BackendConfig>;
}

static INSTALLED: OnceLock<Arc<BackendConfig>> = OnceLock::new();
static FALLBACK_DEFAULT: OnceLock<Arc<BackendConfig>> = OnceLock::new();

/// Installs the Host's default [`BackendConfig`] once during binary startup (`mcpm` or `kaccod`).
pub fn init(config: BackendConfig) -> Result<()> {
    config.validate()?;
    if INSTALLED.set(Arc::new(config)).is_err() {
        bail!("backend configuration has already been initialized");
    }
    Ok(())
}

/// Runs an async future with an explicit task-local [`BackendConfig`], overriding any installed
/// process default without mutating global state.
pub async fn scope<F: Future>(config: Arc<BackendConfig>, fut: F) -> F::Output {
    SCOPED.scope(config, fut).await
}

/// Returns the active [`BackendConfig`] (task-local scope -> process-installed -> built-in default).
pub fn current() -> Arc<BackendConfig> {
    if let Ok(scoped) = SCOPED.try_with(Arc::clone) {
        return scoped;
    }
    if let Some(installed) = INSTALLED.get() {
        return Arc::clone(installed);
    }
    Arc::clone(FALLBACK_DEFAULT.get_or_init(|| Arc::new(BackendConfig::default())))
}
