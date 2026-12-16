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
const MODRINTH_API: &str = "https://api.modrinth.com/v2/";
const MODRINTH_PROJECT_URL: &str = "https://modrinth.com/mod/";
const CURSEFORGE_API: &str = "https://api.curseforge.com/v1/";
const CURSEFORGE_PROXY_API: &str = "https://api.curse.tools/v1/cf/";

/// Canonical upstream catalog, Maven, and Mod API root URLs (`[official]` in `backend/mirrors.toml`).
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
    pub modrinth_api: String,
    pub modrinth_project_url: String,
    pub curseforge_api: String,
    pub curseforge_proxy_api: String,
    pub curseforge_proxy_redirect_workaround: bool,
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
            modrinth_api: MODRINTH_API.to_owned(),
            modrinth_project_url: MODRINTH_PROJECT_URL.to_owned(),
            curseforge_api: CURSEFORGE_API.to_owned(),
            curseforge_proxy_api: CURSEFORGE_PROXY_API.to_owned(),
            curseforge_proxy_redirect_workaround: true,
        }
    }
}

impl OfficialEndpoints {
    pub fn validate(&self) -> Result<()> {
        for (name, raw, reject_query) in [
            ("mojang_manifest", &self.mojang_manifest, false),
            ("eula_url", &self.eula_url, false),
            ("forge_maven", &self.forge_maven, false),
            ("forge_promotions", &self.forge_promotions, false),
            ("neoforge_legacy_maven", &self.neoforge_legacy_maven, false),
            ("neoforge_modern_maven", &self.neoforge_modern_maven, false),
            ("neoforge_manifest", &self.neoforge_manifest, false),
            ("fabric_maven", &self.fabric_maven, false),
            ("fabric_loaders", &self.fabric_loaders, false),
            ("fabric_installers", &self.fabric_installers, false),
            ("authlib_latest", &self.authlib_latest, false),
            ("authlib_artifact_root", &self.authlib_artifact_root, false),
            ("papermc_fill_api", &self.papermc_fill_api, false),
            ("purpur_api", &self.purpur_api, false),
            ("leaves_api", &self.leaves_api, false),
            ("modrinth_api", &self.modrinth_api, true),
            ("modrinth_project_url", &self.modrinth_project_url, true),
            ("curseforge_api", &self.curseforge_api, true),
            ("curseforge_proxy_api", &self.curseforge_proxy_api, true),
        ] {
            crate::config::validate_http_url(raw, &format!("official.{name}"), reject_query)?;
        }
        Ok(())
    }
}
