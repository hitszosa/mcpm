//! Official upstream [`Catalog`] implementation wiring [`OfficialEndpoints`] to each target's
//! single canonical upstream decoder.

use anyhow::Result;

use crate::download::{
    OfficialEndpoints, authlib_injector,
    catalog::{
        AuthlibBuildInfo, Catalog, CatalogEndpoint, FabricInstallerEntry, FabricLoaderEntry,
        ForgePromotions, ForgeVersionEntry, MinecraftVersionList, NeoForgeVersionEntry,
    },
    loader::{fabric, forge, neoforge},
    mojang,
};

/// Official upstream catalog protocol for all supported download targets.
#[derive(Debug, Clone, Default)]
pub struct OfficialCatalog {
    endpoints: OfficialEndpoints,
}

impl OfficialCatalog {
    pub fn new(endpoints: OfficialEndpoints) -> Self {
        Self { endpoints }
    }

    pub fn endpoints(&self) -> &OfficialEndpoints {
        &self.endpoints
    }

    pub fn minecraft_versions_endpoint() -> Result<CatalogEndpoint<MinecraftVersionList>> {
        mojang::official_versions_endpoint(&OfficialEndpoints::default())
    }

    pub fn authlib_latest_endpoint() -> Result<CatalogEndpoint<AuthlibBuildInfo>> {
        authlib_injector::official_latest_endpoint(&OfficialEndpoints::default())
    }

    pub fn authlib_build_endpoint(build: u64) -> Result<CatalogEndpoint<AuthlibBuildInfo>> {
        authlib_injector::official_build_endpoint(&OfficialEndpoints::default(), build)
    }

    pub fn forge_versions_endpoint() -> Result<CatalogEndpoint<Vec<ForgeVersionEntry>>> {
        forge::official_versions_endpoint(&OfficialEndpoints::default())
    }

    pub fn forge_promotions_endpoint() -> Result<CatalogEndpoint<ForgePromotions>> {
        forge::official_promotions_endpoint(&OfficialEndpoints::default())
    }

    pub fn neoforge_versions_endpoint() -> Result<CatalogEndpoint<Vec<NeoForgeVersionEntry>>> {
        neoforge::official_versions_endpoint(&OfficialEndpoints::default())
    }

    pub fn fabric_loaders_endpoint(mc: &str) -> Result<CatalogEndpoint<Vec<FabricLoaderEntry>>> {
        fabric::official_loaders_endpoint(&OfficialEndpoints::default(), mc)
    }

    pub fn fabric_installers_endpoint() -> Result<CatalogEndpoint<Vec<FabricInstallerEntry>>> {
        fabric::official_installers_endpoint(&OfficialEndpoints::default())
    }
}

impl Catalog for OfficialCatalog {
    fn minecraft_versions(&self) -> Result<Option<CatalogEndpoint<MinecraftVersionList>>> {
        Ok(Some(mojang::official_versions_endpoint(&self.endpoints)?))
    }

    fn authlib_latest(&self) -> Result<Option<CatalogEndpoint<AuthlibBuildInfo>>> {
        Ok(Some(authlib_injector::official_latest_endpoint(
            &self.endpoints,
        )?))
    }

    fn authlib_build(&self, build: u64) -> Result<Option<CatalogEndpoint<AuthlibBuildInfo>>> {
        Ok(Some(authlib_injector::official_build_endpoint(
            &self.endpoints,
            build,
        )?))
    }

    fn forge_versions(&self, _mc: &str) -> Result<Option<CatalogEndpoint<Vec<ForgeVersionEntry>>>> {
        Ok(Some(forge::official_versions_endpoint(&self.endpoints)?))
    }

    fn forge_promotions(&self) -> Result<Option<CatalogEndpoint<ForgePromotions>>> {
        Ok(Some(forge::official_promotions_endpoint(&self.endpoints)?))
    }

    fn neoforge_versions(
        &self,
        _mc: &str,
    ) -> Result<Option<CatalogEndpoint<Vec<NeoForgeVersionEntry>>>> {
        Ok(Some(neoforge::official_versions_endpoint(&self.endpoints)?))
    }

    fn fabric_loaders(&self, mc: &str) -> Result<Option<CatalogEndpoint<Vec<FabricLoaderEntry>>>> {
        Ok(Some(fabric::official_loaders_endpoint(
            &self.endpoints,
            mc,
        )?))
    }

    fn fabric_installers(&self) -> Result<Option<CatalogEndpoint<Vec<FabricInstallerEntry>>>> {
        Ok(Some(fabric::official_installers_endpoint(&self.endpoints)?))
    }
}
