//! Concrete [`DownloadSource`] and [`Catalog`] implementations and downloader assembly.

use std::sync::Arc;

use anyhow::{Context, Result, bail};
use url::Url;

pub use super::UrlMapping;
pub use super::config::{MirrorCatalogConfig, MirrorDefinition, MirrorsConfig, OfficialEndpoints};
use super::{Catalog, DownloadConfig, DownloadSource, Downloader, StaticForwarding};

mod bmclapi;
pub use bmclapi::BmclapiCatalog;
mod mapped;
pub use mapped::MappedSource;
mod official;
pub use official::OfficialCatalog;

/// Builds the configured sources in exactly the requested order using `config`'s mirror registry.
/// Unknown source names are configuration errors; no fallback is appended.
pub fn downloader(config: &DownloadConfig) -> Result<Downloader> {
    let mirrors = config.mirrors();
    let sources = config
        .sources()
        .iter()
        .map(|id| -> Result<Arc<dyn DownloadSource>> {
            if id == "official" {
                return Ok(Arc::new(OfficialSource::with_endpoints(
                    mirrors.official.clone(),
                )));
            }
            if let Some(definition) = mirrors.mirrors.get(id) {
                return Ok(Arc::new(build_mapped_source(id, definition)?));
            }
            bail!("unknown download source {id:?}")
        })
        .collect::<Result<_>>()?;
    Downloader::with_metadata(
        sources,
        config.options(),
        config.user_agent(),
        mirrors.official.clone(),
    )
}

/// Uses the original HTTP(S) address without translation.
#[derive(Debug, Clone, Default)]
pub struct OfficialSource {
    catalog: OfficialCatalog,
}

impl OfficialSource {
    pub fn with_endpoints(endpoints: OfficialEndpoints) -> Self {
        Self {
            catalog: OfficialCatalog::new(endpoints),
        }
    }
}

impl DownloadSource for OfficialSource {
    fn id(&self) -> &str {
        "official"
    }

    fn translate(&self, original: &Url) -> Result<Vec<Url>> {
        Ok(vec![original.clone()])
    }

    fn static_forwarding(&self) -> Result<Option<StaticForwarding>> {
        Ok(Some(StaticForwarding::Direct))
    }

    fn catalog(&self) -> Option<&dyn Catalog> {
        Some(&self.catalog)
    }
}

/// BMCLAPI's protocol-compatible mirrors combined with its Forge/NeoForge catalog overrides.
pub fn bmclapi() -> Result<MappedSource> {
    build_mapped_source("bmclapi", &MirrorDefinition::bmclapi_default())
}

/// Instantiates a concrete [`MappedSource`] from a validated [`MirrorDefinition`].
pub fn build_mapped_source(id: &str, definition: &MirrorDefinition) -> Result<MappedSource> {
    let mappings = definition.resolve_mappings(id)?;
    let mut source = MappedSource::new(id.to_owned(), mappings)
        .with_context(|| format!("invalid mapping table for mirror {id:?}"))?;
    if let Some(catalog) = &definition.catalog {
        catalog.validate(id)?;
        if !catalog.is_empty() {
            source = source.with_catalog(Arc::new(BmclapiCatalog::new(catalog.clone())));
        }
    }
    Ok(source)
}
