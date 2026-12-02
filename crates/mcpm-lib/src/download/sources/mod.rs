//! Built-in and configurable URL mappings; concrete sources and catalogs are assembled here.

use std::{collections::BTreeMap, sync::Arc};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use url::Url;

pub use super::UrlMapping;
use super::{Catalog, DownloadConfig, DownloadSource, Downloader, MappingTable};
use crate::config::{ensure_version, validate_http_url};

mod bmclapi;
pub use bmclapi::{BmclapiCatalog, MirrorCatalogConfig};
mod mapped;
pub use mapped::MappedSource;
mod official;
pub(crate) use official::NEOFORGE_LEGACY_MC;
pub use official::{OfficialCatalog, OfficialEndpoints};

const BMCLAPI_ROOT: &str = "https://bmclapi2.bangbang93.com";
const BMCLAPI_MAPPINGS: [(&str, &str); 13] = [
    ("https://launchermeta.mojang.com/", "/"),
    ("https://piston-meta.mojang.com/", "/"),
    ("https://piston-data.mojang.com/", "/"),
    ("https://launcher.mojang.com/", "/"),
    ("https://resources.download.minecraft.net/", "/assets/"),
    ("https://libraries.minecraft.net/", "/libraries/"),
    ("https://maven.minecraftforge.net/", "/maven/"),
    ("https://files.minecraftforge.net/maven/", "/maven/"),
    ("https://maven.neoforged.net/releases/", "/maven/"),
    ("https://meta.fabricmc.net/", "/fabric-meta/"),
    ("https://maven.fabricmc.net/", "/maven/"),
    ("https://maven.creeperhost.net/", "/maven/"),
    (
        "https://authlib-injector.yushi.moe/",
        "/mirrors/authlib-injector/",
    ),
];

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
                return Ok(Arc::new(definition.build_source(id)?));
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

    fn mapping_table(&self) -> Result<Option<MappingTable>> {
        Ok(Some(MappingTable::empty()))
    }

    fn catalog(&self) -> Option<&dyn Catalog> {
        Some(&self.catalog)
    }
}

/// BMCLAPI's protocol-compatible mirrors combined with its Forge/NeoForge catalog overrides.
pub fn bmclapi() -> Result<MappedSource> {
    MirrorDefinition::bmclapi_default().build_source("bmclapi")
}

// region: MirrorsConfig (`backend/mirrors.toml`)

/// Upstream endpoint table and named mirror registry (`backend/mirrors.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MirrorsConfig {
    pub official: OfficialEndpoints,
    pub mirrors: BTreeMap<String, MirrorDefinition>,
}

impl Default for MirrorsConfig {
    fn default() -> Self {
        let mut mirrors = BTreeMap::new();
        mirrors.insert("bmclapi".to_owned(), MirrorDefinition::bmclapi_default());
        Self {
            official: OfficialEndpoints::default(),
            mirrors,
        }
    }
}

impl MirrorsConfig {
    pub fn from_toml_str(input: &str) -> Result<Self> {
        let doc: MirrorsDocument =
            toml::from_str(input).context("invalid mirrors.toml configuration")?;
        ensure_version(doc.version, 1, "mirrors.toml")?;
        let mut mirrors = Self::default().mirrors;
        for (id, definition) in doc.mirrors {
            mirrors.insert(id, definition);
        }
        let config = Self {
            official: doc.official,
            mirrors,
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        self.official.validate()?;
        for (id, definition) in &self.mirrors {
            ensure!(
                !id.trim().is_empty() && id != "official",
                "invalid mirror identifier {id:?}; 'official' is reserved"
            );
            definition.validate(id)?;
        }
        Ok(())
    }
}

/// Single mirror definition (`[mirrors.<name>]` in `backend/mirrors.toml`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MirrorDefinition {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog: Option<MirrorCatalogConfig>,
    pub mappings: BTreeMap<String, String>,
}

impl MirrorDefinition {
    pub fn bmclapi_default() -> Self {
        let mappings = BMCLAPI_MAPPINGS
            .into_iter()
            .map(|(original, path)| (original.to_owned(), path.to_owned()))
            .collect();
        Self {
            root: Some(BMCLAPI_ROOT.to_owned()),
            catalog: Some(MirrorCatalogConfig::bmclapi_default()),
            mappings,
        }
    }

    pub fn validate(&self, id: &str) -> Result<()> {
        let _ = self.build_source(id)?;
        Ok(())
    }

    pub fn build_source(&self, id: &str) -> Result<MappedSource> {
        let root = self
            .root
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if let Some(root_url) = root {
            validate_http_url(root_url, &format!("mirrors.{id}.root"), false)?;
        }
        let mut mappings = Vec::with_capacity(self.mappings.len());
        for (original, target) in &self.mappings {
            let target_trimmed = target.trim();
            let resolved_target =
                if target_trimmed.starts_with("http://") || target_trimmed.starts_with("https://") {
                    Url::parse(target_trimmed).with_context(|| {
                        format!("invalid target URL {target_trimmed:?} in mirrors.{id}.mappings")
                    })?
                } else {
                    let base = root.with_context(|| {
                        format!(
                            "relative mapping {target_trimmed:?} in mirrors.{id}.mappings requires mirrors.{id}.root"
                        )
                    })?;
                    let joined = format!(
                        "{}/{}",
                        base.trim_end_matches('/'),
                        target_trimmed.trim_start_matches('/')
                    );
                    Url::parse(&joined).with_context(|| {
                        format!("invalid joined URL {joined:?} in mirrors.{id}.mappings")
                    })?
                };
            let original_url = Url::parse(original).with_context(|| {
                format!("invalid upstream URL {original:?} in mirrors.{id}.mappings")
            })?;
            mappings.push(UrlMapping::new(original_url, resolved_target)?);
        }
        let mut source = MappedSource::new(id.to_owned(), mappings)
            .with_context(|| format!("invalid mapping table for mirror {id:?}"))?;
        if let Some(catalog) = &self.catalog {
            catalog.validate(id)?;
            if !catalog.is_empty() {
                source = source.with_catalog(Arc::new(BmclapiCatalog::new(catalog.clone())));
            }
        }
        Ok(source)
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct MirrorsDocument {
    version: u32,
    official: OfficialEndpoints,
    mirrors: BTreeMap<String, MirrorDefinition>,
}

impl Default for MirrorsDocument {
    fn default() -> Self {
        Self {
            version: 1,
            official: OfficialEndpoints::default(),
            mirrors: BTreeMap::new(),
        }
    }
}

// endregion
