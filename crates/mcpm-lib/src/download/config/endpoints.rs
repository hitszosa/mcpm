//! Pure canonical upstream endpoint URLs (`[official]` in `backend/mirrors.toml`).
//!
//! Contains only validated URL configuration data without depending on any concrete
//! [`crate::download::DownloadSource`] or [`crate::download::Catalog`] implementation.

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::download::eula::EULA_URL;

const MOJANG_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const FORGE_MAVEN_ROOT: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";
const FORGE_PROMOTIONS: &str =
    "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";
const NEOFORGE_LEGACY_MAVEN_ROOT: &str =
    "https://maven.neoforged.net/releases/net/neoforged/forge";
const NEOFORGE_MODERN_MAVEN_ROOT: &str =
    "https://maven.neoforged.net/releases/net/neoforged/neoforge";
const NEOFORGE_MANIFEST: &str = "https://launcher-meta.modrinth.com/neo/v0/manifest.json";
const FABRIC_MAVEN_ROOT: &str = "https://maven.fabricmc.net/";
const FABRIC_LOADERS_ROOT: &str = "https://meta.fabricmc.net/v2/versions/loader";
const FABRIC_INSTALLERS: &str = "https://meta.fabricmc.net/v2/versions/installer";
const AUTHLIB_LATEST: &str = "https://authlib-injector.yushi.moe/artifact/latest.json";
const AUTHLIB_ARTIFACT_ROOT: &str = "https://authlib-injector.yushi.moe/artifact/";
const PAPERMC_FILL_API: &str = "https://fill.papermc.io/v3/";
const PURPUR_API: &str = "https://api.purpurmc.org/v2/";
const LEAVES_API: &str = "https://api.leavesmc.org/v2/";

/// Canonical upstream catalog and Maven root URLs (`[official]` in `backend/mirrors.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OfficialEndpoints {
    pub mojang_manifest: String,
    pub eula_url: String,
    pub forge_maven: String,
    pub forge_promotions: String,
    pub neoforge_legacy_maven: String,
    pub neoforge_modern_maven: String,
    pub neoforge_manifest: String,
    pub fabric_maven: String,
    pub fabric_loaders: String,
    pub fabric_installers: String,
    pub authlib_latest: String,
    pub authlib_artifact_root: String,
    pub papermc_fill_api: String,
    pub purpur_api: String,
    pub leaves_api: String,
}

impl Default for OfficialEndpoints {
    fn default() -> Self {
        Self {
            mojang_manifest: MOJANG_MANIFEST.to_owned(),
            eula_url: EULA_URL.to_owned(),
            forge_maven: FORGE_MAVEN_ROOT.to_owned(),
            forge_promotions: FORGE_PROMOTIONS.to_owned(),
            neoforge_legacy_maven: NEOFORGE_LEGACY_MAVEN_ROOT.to_owned(),
            neoforge_modern_maven: NEOFORGE_MODERN_MAVEN_ROOT.to_owned(),
            neoforge_manifest: NEOFORGE_MANIFEST.to_owned(),
            fabric_maven: FABRIC_MAVEN_ROOT.to_owned(),
            fabric_loaders: FABRIC_LOADERS_ROOT.to_owned(),
            fabric_installers: FABRIC_INSTALLERS.to_owned(),
            authlib_latest: AUTHLIB_LATEST.to_owned(),
            authlib_artifact_root: AUTHLIB_ARTIFACT_ROOT.to_owned(),
            papermc_fill_api: PAPERMC_FILL_API.to_owned(),
            purpur_api: PURPUR_API.to_owned(),
            leaves_api: LEAVES_API.to_owned(),
        }
    }
}

impl OfficialEndpoints {
    pub fn validate(&self) -> Result<()> {
        for (name, raw) in [
            ("mojang_manifest", &self.mojang_manifest),
            ("eula_url", &self.eula_url),
            ("forge_maven", &self.forge_maven),
            ("forge_promotions", &self.forge_promotions),
            ("neoforge_legacy_maven", &self.neoforge_legacy_maven),
            ("neoforge_modern_maven", &self.neoforge_modern_maven),
            ("neoforge_manifest", &self.neoforge_manifest),
            ("fabric_maven", &self.fabric_maven),
            ("fabric_loaders", &self.fabric_loaders),
            ("fabric_installers", &self.fabric_installers),
            ("authlib_latest", &self.authlib_latest),
            ("authlib_artifact_root", &self.authlib_artifact_root),
            ("papermc_fill_api", &self.papermc_fill_api),
            ("purpur_api", &self.purpur_api),
            ("leaves_api", &self.leaves_api),
        ] {
            crate::config::validate_http_url(raw, &format!("official.{name}"), false)?;
        }
        Ok(())
    }
}
