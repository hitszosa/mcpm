//! Pure TOML schema and validation for named mirror definitions (`backend/mirrors.toml`).
//!
//! Owns mirror configuration decoding and URL-mapping resolution without depending on
//! concrete [`crate::download::DownloadSource`] or [`crate::download::Catalog`] implementations.

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use url::Url;

use super::OfficialEndpoints;
use crate::{
    config::{ensure_version, validate_http_url},
    download::UrlMapping,
};

const BMCLAPI_ROOT: &str = "https://bmclapi2.bangbang93.com";
const BMCLAPI_FORGE_MC_ROOT: &str = "https://bmclapi2.bangbang93.com/forge/minecraft";
const BMCLAPI_FORGE_PROMOS: &str = "https://bmclapi2.bangbang93.com/forge/promos";
const BMCLAPI_NEOFORGE_LIST_ROOT: &str = "https://bmclapi2.bangbang93.com/neoforge/list";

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

const MCIM_ROOT: &str = "https://mod.mcimirror.top";

const MCIM_MAPPINGS: [(&str, &str); 5] = [
    ("https://cdn.modrinth.com/data/", "/data/"),
    ("https://edge.forgecdn.net/files/", "/files/"),
    ("https://mediafilez.forgecdn.net/files/", "/files/"),
    ("https://api.modrinth.com/", "/modrinth/"),
    ("https://api.curseforge.com/", "/curseforge/"),
];

/// Upstream endpoint table and named mirror registry (`backend/mirrors.toml`, version 2).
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
        mirrors.insert("mcim".to_owned(), MirrorDefinition::mcim_default());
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
        ensure_version(doc.version, 2, "mirrors.toml")?;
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "kacco_rich::option_serde_markup"
    )]
    pub copyright: Option<kacco_rich::Rich>,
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
            name: Some("BMCLAPI".to_owned()),
            root: Some(BMCLAPI_ROOT.to_owned()),
            copyright: Some(kacco_rich::rich!(
                "> Mirror service provided by [BMCLAPI](secondary) (bangbang93): `https://bmclapidoc.bangbang93.com/`"
            )),
            catalog: Some(MirrorCatalogConfig::bmclapi_default()),
            mappings,
        }
    }

    pub fn mcim_default() -> Self {
        let mappings = MCIM_MAPPINGS
            .into_iter()
            .map(|(original, path)| (original.to_owned(), path.to_owned()))
            .collect();
        Self {
            name: Some("MCIM".to_owned()),
            root: Some(MCIM_ROOT.to_owned()),
            copyright: Some(kacco_rich::rich!(
                "> Mirror service provided by [MCIM](secondary) (z0z0r4): `https://mod.mcimirror.top/`"
            )),
            catalog: None,
            mappings,
        }
    }

    pub fn validate(&self, id: &str) -> Result<()> {
        if let Some(name) = &self.name {
            ensure!(
                !name.trim().is_empty(),
                "mirrors.{id}.name cannot be empty"
            );
        }
        let _ = self.resolve_mappings(id)?;
        if let Some(catalog) = &self.catalog {
            catalog.validate(id)?;
        }
        Ok(())
    }

    /// Validates and expands this mirror definition's prefix mappings into [`UrlMapping`] entries.
    pub fn resolve_mappings(&self, id: &str) -> Result<Vec<UrlMapping>> {
        ensure!(!id.trim().is_empty(), "download source ID cannot be empty");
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
        Ok(mappings)
    }
}

/// Optional mirror-specific JSON catalog endpoints (`[mirrors.<name>.catalog]` in `mirrors.toml`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MirrorCatalogConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forge_mc_root: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forge_promos: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub neoforge_list_root: Option<String>,
}

impl MirrorCatalogConfig {
    pub fn bmclapi_default() -> Self {
        Self {
            forge_mc_root: Some(BMCLAPI_FORGE_MC_ROOT.to_owned()),
            forge_promos: Some(BMCLAPI_FORGE_PROMOS.to_owned()),
            neoforge_list_root: Some(BMCLAPI_NEOFORGE_LIST_ROOT.to_owned()),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.forge_mc_root.is_none()
            && self.forge_promos.is_none()
            && self.neoforge_list_root.is_none()
    }

    pub fn validate(&self, mirror_id: &str) -> Result<()> {
        for (field, value) in [
            ("forge_mc_root", &self.forge_mc_root),
            ("forge_promos", &self.forge_promos),
            ("neoforge_list_root", &self.neoforge_list_root),
        ] {
            if let Some(raw) = value {
                validate_http_url(raw, &format!("mirrors.{mirror_id}.catalog.{field}"), false)?;
            }
        }
        Ok(())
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
            version: 2,
            official: OfficialEndpoints::default(),
            mirrors: BTreeMap::new(),
        }
    }
}
