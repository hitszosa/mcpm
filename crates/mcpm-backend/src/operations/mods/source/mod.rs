//! Host source operations, safe configurations, and lazy configured-provider construction.

use anyhow::{Result, bail};
use configuration::Kind;
use mcpm_lib::source::{Source, SourceId, curseforge::CurseForgeSource, modrinth::ModrinthSource};

pub mod download;
pub mod files;
pub mod identify;
pub mod search;
pub mod server;

mod configuration;
mod credential;

pub use configuration::{Configuration, Description};
pub use credential::Credential;

/// Constructs a request client only when the caller needs an uncached request, using the
/// active Host [`SourcesHttpConfig`](mcpm_lib::source::SourcesHttpConfig).
pub(crate) fn build_source(configuration: &Configuration) -> Result<Box<dyn Source>> {
    build_source_with_config(configuration, &crate::config::current().sources)
}

/// Constructs a request client using an explicit Host [`SourcesHttpConfig`](mcpm_lib::source::SourcesHttpConfig).
pub(crate) fn build_source_with_config(
    configuration: &Configuration,
    http_config: &mcpm_lib::source::SourcesHttpConfig,
) -> Result<Box<dyn Source>> {
    let kind = configuration
        .kind()
        .ok_or_else(|| anyhow::anyhow!("source must be modrinth, curseforge, or curseforge@KEY"))?;
    if let Kind::CurseForge { key: Some(key) } = &kind
        && key.is_empty()
    {
        bail!("curseforge@ requires a non-empty API key");
    }
    match kind {
        Kind::Modrinth => Ok(Box::new(ModrinthSource::from_config(
            SourceId("modrinth".into()),
            http_config,
        )?)),
        Kind::CurseForge { key } => Ok(Box::new(CurseForgeSource::from_config(
            SourceId("curseforge".into()),
            http_config,
            key,
        )?)),
    }
}
