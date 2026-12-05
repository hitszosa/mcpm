//! Single TOML codec for frontend Mod platform query preferences and personal credentials
//! (`frontend/sources.toml`).

use anyhow::{Context, Result, bail, ensure};
use kacco_lib::config::ensure_version;
use serde::{Deserialize, Serialize};

pub(crate) const DEFAULT_PAGE_LIMIT: u32 = 20;

/// Frontend Mod source query defaults and optional personal credentials (`frontend/sources.toml`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct FrontendSourcesConfig {
    pub(crate) query: FrontendSourcesQueryConfig,
    pub(crate) curseforge: CurseForgeCredentialConfig,
}

impl FrontendSourcesConfig {
    pub(crate) fn from_toml_str(input: &str) -> Result<Self> {
        let doc: Document =
            toml::from_str(input).context("invalid frontend/sources.toml configuration")?;
        ensure_version(doc.version, 1, "sources.toml")?;
        let config = Self {
            query: doc.query,
            curseforge: doc.curseforge,
        };
        config.validate()?;
        Ok(config)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            !self.query.default_sources.is_empty(),
            "sources.query.default_sources must not be empty"
        );
        for source in &self.query.default_sources {
            ensure!(
                !source.trim().is_empty(),
                "sources.query.default_sources entries must not be empty"
            );
        }
        match self.query.search_sort.trim().to_ascii_lowercase().as_str() {
            "default" | "downloads" | "updated" | "newest" => {}
            other => bail!(
                "invalid sources.query.search_sort {other:?}; expected default, downloads, updated, or newest"
            ),
        }
        ensure!(
            (1..=100).contains(&self.query.page_limit),
            "sources.query.page_limit must be between 1 and 100"
        );
        Ok(())
    }

    /// Returns the trimmed personal CurseForge API key, if configured.
    pub(crate) fn curseforge_api_key(&self) -> Option<&str> {
        let trimmed = self.curseforge.api_key.trim();
        (!trimmed.is_empty()).then_some(trimmed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct FrontendSourcesQueryConfig {
    pub(crate) default_sources: Vec<String>,
    pub(crate) search_sort: String,
    pub(crate) page_limit: u32,
}

impl Default for FrontendSourcesQueryConfig {
    fn default() -> Self {
        Self {
            default_sources: vec!["modrinth".to_owned(), "curseforge".to_owned()],
            search_sort: "downloads".to_owned(),
            page_limit: DEFAULT_PAGE_LIMIT,
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct CurseForgeCredentialConfig {
    pub(crate) api_key: String,
}

impl std::fmt::Debug for CurseForgeCredentialConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CurseForgeCredentialConfig")
            .field(
                "api_key",
                if self.api_key.trim().is_empty() {
                    &""
                } else {
                    &"<redacted>"
                },
            )
            .finish()
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Document {
    version: u32,
    query: FrontendSourcesQueryConfig,
    curseforge: CurseForgeCredentialConfig,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            version: 1,
            query: FrontendSourcesQueryConfig::default(),
            curseforge: CurseForgeCredentialConfig::default(),
        }
    }
}
