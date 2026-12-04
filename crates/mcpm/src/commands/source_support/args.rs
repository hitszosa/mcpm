//! Safe source-selection arguments forwarded intact to Host operations.

use anyhow::{Result, ensure};
use clap::{Args, ValueEnum};
use mcpm_backend::operations::mods::source::{Configuration, Description, validate_unique_sources};
use mcpm_lib::source::ReleaseType;

/// Shared release-channel CLI option for remote file listing and downloads.
#[derive(Clone, Copy, ValueEnum, Debug)]
pub(super) enum Channel {
    Release,
    Beta,
    Alpha,
}

impl From<Channel> for ReleaseType {
    fn from(value: Channel) -> Self {
        match value {
            Channel::Release => Self::Release,
            Channel::Beta => Self::Beta,
            Channel::Alpha => Self::Alpha,
        }
    }
}

#[derive(Args)]
pub(in crate::commands) struct SourcesArgs {
    /// Comma-separated source list; explicit selections replace the default pair.
    #[arg(long, value_name = "SOURCES", value_delimiter = ',')]
    sources: Option<Vec<Configuration>>,
    /// Select a source; repeat or combine with --sources. Accepts curseforge@KEY.
    #[arg(long, value_name = "SOURCE", value_delimiter = ',')]
    source: Vec<Configuration>,
}

impl SourcesArgs {
    pub fn selected(&self) -> Result<Vec<Configuration>> {
        Ok(self
            .selected_described()?
            .into_iter()
            .map(|(configuration, _)| configuration)
            .collect())
    }

    pub fn selected_described(&self) -> Result<Vec<(Configuration, Description)>> {
        let sources_config = &crate::config::get().sources;
        let mut selected = self.sources.clone().unwrap_or_else(|| {
            if self.source.is_empty() {
                sources_config
                    .query
                    .default_sources
                    .iter()
                    .map(|name| Configuration::from(name.as_str()))
                    .collect()
            } else {
                Vec::new()
            }
        });
        selected.extend(self.source.iter().cloned());
        ensure!(!selected.is_empty(), "select at least one source");
        ensure!(
            selected.iter().all(|source| !source.is_empty()),
            "source names cannot be empty"
        );
        let descriptions = validate_unique_sources(&selected)?;
        let key = sources_config.curseforge_api_key();
        Ok(selected
            .into_iter()
            .map(|source| source.with_default_curseforge_key(key))
            .zip(descriptions)
            .collect())
    }

    /// Rejects targets whose explicit `<source>:` prefix is absent from the active source selection.
    pub fn ensure_selected_source(
        described: &[(Configuration, Description)],
        explicit: Option<&str>,
        raw: &str,
    ) -> Result<()> {
        if let Some(explicit) = explicit {
            ensure!(
                described.iter().any(|(_, desc)| desc.id.0 == explicit),
                "target {raw:?} specifies source {explicit:?}, which is not in the selected sources",
            );
        }
        Ok(())
    }
}

impl std::fmt::Debug for SourcesArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(
                self.sources
                    .iter()
                    .flatten()
                    .chain(&self.source)
                    .map(Configuration::label),
            )
            .finish()
    }
}
