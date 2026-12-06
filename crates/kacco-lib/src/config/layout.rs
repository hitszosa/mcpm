//! Process-wide and task-scoped application directory layout (`AppLayout`),
//! acting as the single source of truth for workspace metadata directories and filenames.

use std::{
    ffi::OsStr,
    future::Future,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use anyhow::{Result, bail, ensure};

pub const DEFAULT_APP_NAME: &str = "kacco";

tokio::task_local! {
    static SCOPED: Arc<AppLayout>;
}

static INSTALLED: OnceLock<Arc<AppLayout>> = OnceLock::new();
static FALLBACK_DEFAULT: OnceLock<Arc<AppLayout>> = OnceLock::new();

/// Canonical directory and manifest names derived from one application identifier (e.g. `"kacco"` or `"mcpm"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppLayout {
    app_name: String,
    meta_dir_name: String,
    workspace_manifest_name: String,
    cache_init_lock_name: String,
    default_mods_cache_path: PathBuf,
}

impl AppLayout {
    /// Derives all metadata directory and manifest names from a validated single-segment `app_name`.
    pub fn from_app_name(app_name: &str) -> Result<Self> {
        let trimmed = app_name.trim();
        ensure!(
            !trimmed.is_empty()
                && trimmed.as_bytes()[0].is_ascii_alphanumeric()
                && trimmed
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
            "invalid application name {app_name:?}; expected non-empty ASCII starting with alphanumeric and containing only alphanumeric, '-' or '_'"
        );
        let app_name = trimmed.to_owned();
        let meta_dir_name = format!(".{app_name}");
        let workspace_manifest_name = format!("{app_name}.json");
        let cache_init_lock_name = format!(".{app_name}-cache-init.lock");
        let default_mods_cache_path = PathBuf::from(format!("~/.{app_name}/cache/mods"));
        Ok(Self {
            app_name,
            meta_dir_name,
            workspace_manifest_name,
            cache_init_lock_name,
            default_mods_cache_path,
        })
    }

    pub fn app_name(&self) -> &str {
        &self.app_name
    }

    pub fn meta_dir_name(&self) -> &str {
        &self.meta_dir_name
    }

    pub fn workspace_manifest_name(&self) -> &str {
        &self.workspace_manifest_name
    }

    pub fn cache_init_lock_name(&self) -> &str {
        &self.cache_init_lock_name
    }

    pub fn default_mods_cache_path(&self) -> &Path {
        &self.default_mods_cache_path
    }

    /// `<root>/<meta_dir_name>` (e.g. `<root>/.kacco` or `<root>/.mcpm`).
    pub fn meta_dir(&self, root: &Path) -> PathBuf {
        root.join(&self.meta_dir_name)
    }

    /// `<root>/<meta_dir_name>/<rel>` (e.g. `<root>/.kacco/server.json`).
    pub fn meta_path(&self, root: &Path, rel: impl AsRef<Path>) -> PathBuf {
        self.meta_dir(root).join(rel)
    }

    /// Relative path `<meta_dir_name>/<rel>` (e.g. `.kacco/stash/blob`).
    pub fn relative_meta_path(&self, rel: impl AsRef<Path>) -> PathBuf {
        PathBuf::from(&self.meta_dir_name).join(rel)
    }

    /// Checks whether a single path component matches `meta_dir_name` (ASCII case-insensitive).
    pub fn is_meta_dir_component(&self, component: &OsStr) -> bool {
        component.eq_ignore_ascii_case(&self.meta_dir_name)
    }

    /// Checks whether a single path component matches a reserved workspace-root entry
    /// (`<meta_dir_name>`, `<workspace_manifest_name>`, `conf.toml`, `launch.toml`, or `node.toml`).
    pub fn is_reserved_server_root_entry(&self, component: &OsStr) -> bool {
        component.eq_ignore_ascii_case(&self.meta_dir_name)
            || component.eq_ignore_ascii_case(&self.workspace_manifest_name)
            || component.eq_ignore_ascii_case("conf.toml")
            || component.eq_ignore_ascii_case("launch.toml")
            || component.eq_ignore_ascii_case("node.toml")
    }
}

impl Default for AppLayout {
    fn default() -> Self {
        Self::from_app_name(DEFAULT_APP_NAME).expect("default app name is valid")
    }
}

/// Installs the process-wide [`AppLayout`] once during binary startup (e.g. `mcpm` or `kaccod`).
pub fn init(layout: AppLayout) -> Result<()> {
    if INSTALLED.set(Arc::new(layout)).is_err() {
        bail!("application layout has already been initialized");
    }
    Ok(())
}

/// Runs an async future with a task-local [`AppLayout`], overriding any process default.
///
/// Note: because this uses `tokio::task_local!`, the override applies only to the current task
/// and is not automatically inherited by spawned tasks (`tokio::spawn` / `spawn_blocking`).
/// Application entrypoints should use [`init`] once at process startup.
pub async fn scope<F: Future>(layout: Arc<AppLayout>, fut: F) -> F::Output {
    SCOPED.scope(layout, fut).await
}

/// Returns the active [`AppLayout`] (task-local scope -> process-installed -> `"kacco"` default).
pub fn current() -> Arc<AppLayout> {
    if let Ok(scoped) = SCOPED.try_with(Arc::clone) {
        return scoped;
    }
    if let Some(installed) = INSTALLED.get() {
        return Arc::clone(installed);
    }
    Arc::clone(FALLBACK_DEFAULT.get_or_init(|| Arc::new(AppLayout::default())))
}
