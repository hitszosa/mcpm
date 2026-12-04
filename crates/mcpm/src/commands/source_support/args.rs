//! Safe source-selection arguments forwarded intact to Host operations.

use anyhow::{Result, ensure};
use clap::{Args, ValueEnum};
use mcpm_backend::operations::mods::source::{
    Configuration, Description, ensure_selected_source, validate_unique_sources,
};
use mcpm_lib::source::ReleaseType;
use mcpm_rich::rich;

use crate::help;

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
    #[arg(
        long,
        value_name = "SOURCES",
        value_delimiter = ',',
        help = help::inline(&rich!(
            "Comma-separated source list (default: [modrinth](primary), [curseforge](primary) from `sources.toml`); replaces the default pair"
        ))
    )]
    sources: Option<Vec<Configuration>>,
    #[arg(
        long,
        value_name = "SOURCE",
        value_delimiter = ',',
        help = help::inline(&rich!(
            "Select a source; repeat or combine with `--sources`. Accepts `curseforge@KEY`"
        ))
    )]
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
        ensure_selected_source(
            described.iter().map(|(_, desc)| desc.id.0.as_str()),
            explicit,
            raw,
        )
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
