//! Shared Host-side Mod scopes, selection and loading, independent of CLI and presentation.

use std::path::PathBuf;

use anyhow::{Context, Result};
use kacco_lib::local::{
    cache::mods::ModsCacheSelection,
    mcmod::{
        ModFile,
        dependency::graph::{candidate::ExternalCandidate, identifier::DependencyIdentifier},
    },
    modloader::ModLoaderKind,
    runtime::RuntimeEnvironment,
};
use serde::{Deserialize, Serialize};

pub mod inspection;
pub(crate) mod list_selection;
pub mod mod_records;
pub mod scan;
pub mod selection;

/// The file-owning scope; paths are interpreted only by the execution host.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum ScopeInput {
    Directory {
        directory: PathBuf,
        loaders: Vec<String>,
        cache: Option<ModsCacheSelection>,
    },
    Server {
        path: PathBuf,
        no_cache: bool,
    },
}

impl ScopeInput {
    /// Resolve loader, runtime and container rules through their existing owners.
    pub fn resolve(self) -> Result<ResolvedScope> {
        self.resolve_with_config(&crate::config::current())
    }

    /// Resolve loader, runtime and container rules using an explicit Host [`BackendConfig`].
    pub fn resolve_with_config(
        self,
        config: &crate::config::BackendConfig,
    ) -> Result<ResolvedScope> {
        match self {
            Self::Directory {
                directory,
                loaders,
                cache,
            } => {
                let hide_unrecognized = !loaders.is_empty();
                let selected = if hide_unrecognized {
                    loaders
                        .into_iter()
                        .map(|id| {
                            id.parse::<ModLoaderKind>()
                                .with_context(|| format!("unavailable mod loader: {id}"))
                        })
                        .collect::<Result<Vec<_>>>()?
                } else {
                    ModLoaderKind::ALL.to_vec()
                };
                Ok(ResolvedScope {
                    scope: selection::Scope::directory(directory.clone()),
                    directory,
                    loaders: selected,
                    environment: config.runtime_environment()?.with_mods_cache(cache),
                    hide_unrecognized,
                    external: Vec::new(),
                })
            }
            Self::Server { path, no_cache } => {
                let server = crate::workspace::load_server(path)?;
                let container = server
                    .mods()
                    .with_context(|| super::source::server::no_mod_loader_reason(&server))?;
                let loader = container.loader();
                let loader_kind = loader.loader;
                let loader_modid = loader_kind.instance().builtin_mod_id();
                let external = [
                    ("minecraft", server.metadata().minecraft_version.as_str()),
                    (loader_modid, loader.version.as_str()),
                ]
                .into_iter()
                .map(|(id, version)| ExternalCandidate {
                    identifier: DependencyIdentifier::from_parts(loader_kind, id.to_owned()),
                    version: Some(version.to_owned()),
                })
                .collect();
                let directory = container.directory().path().to_owned();
                let environment = if no_cache {
                    server.runtime().clone().with_mods_cache(None)
                } else {
                    let mut environment = config.runtime_environment()?;
                    environment.cache.stash = server.runtime().cache.stash.clone();
                    environment
                };
                Ok(ResolvedScope {
                    scope: selection::Scope::container(directory.clone()),
                    directory,
                    loaders: vec![loader_kind],
                    environment,
                    hide_unrecognized: true,
                    external,
                })
            }
        }
    }
}

/// Resolved resources stay within backend work and never cross the transport.
pub struct ResolvedScope {
    pub scope: selection::Scope,
    pub directory: PathBuf,
    pub loaders: Vec<ModLoaderKind>,
    pub environment: RuntimeEnvironment,
    pub hide_unrecognized: bool,
    pub external: Vec<ExternalCandidate>,
}

/// Preserve the library's stable metadata presentation order after acquisition.
pub fn sort_metadata(file: &mut ModFile) {
    file.metadata.sort_by_key(|meta| meta.loader);
}

/// Freeze the Host cache identity before subsequent source lookups.
pub fn cache_selection(environment: &RuntimeEnvironment) -> Result<Option<ModsCacheSelection>> {
    Ok(environment
        .mods_cache()?
        .map(|cache| ModsCacheSelection::Directory {
            path: cache.path().to_owned(),
        }))
}
