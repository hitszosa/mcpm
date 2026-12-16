//! Official upstream [`Catalog`] implementation wiring [`OfficialEndpoints`] to each target's
//! single canonical upstream decoder.

use anyhow::Result;

use crate::download::{
    OfficialEndpoints, authlib_injector,
    catalog::{
        AuthlibBuildInfo, Catalog, CatalogEndpoint, CoreBuildEntry, CoreVersionList,
        FabricInstallerEntry, FabricLoaderEntry, ForgePromotions, ForgeVersionEntry,
        MinecraftVersionList, NeoForgeVersionEntry, PurpurBuildDetail, PurpurBuildList,
    },
    core::{CoreKind, leaves, papermc, purpur},
    loader::{fabric, forge, neoforge},
    mojang, velocity,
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

    pub fn core_versions_endpoint(kind: CoreKind) -> Result<CatalogEndpoint<CoreVersionList>> {
        core_versions_for(&OfficialEndpoints::default(), kind)
    }

    pub fn core_builds_endpoint(
        kind: CoreKind,
        mc: &str,
    ) -> Result<Option<CatalogEndpoint<Vec<CoreBuildEntry>>>> {
        core_builds_for(&OfficialEndpoints::default(), kind, mc)
    }

    pub fn purpur_builds_endpoint(mc: &str) -> Result<CatalogEndpoint<PurpurBuildList>> {
        purpur::official_builds_endpoint(&OfficialEndpoints::default(), mc)
    }

    pub fn purpur_build_detail_endpoint(
        mc: &str,
        build: &str,
    ) -> Result<CatalogEndpoint<PurpurBuildDetail>> {
        purpur::official_build_detail_endpoint(&OfficialEndpoints::default(), mc, build)
    }

    pub fn velocity_versions_endpoint() -> Result<CatalogEndpoint<CoreVersionList>> {
        velocity::official_versions_endpoint(&OfficialEndpoints::default())
    }

    pub fn velocity_builds_endpoint(version: &str) -> Result<CatalogEndpoint<Vec<CoreBuildEntry>>> {
        velocity::official_builds_endpoint(&OfficialEndpoints::default(), version)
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

    fn core_versions(&self, kind: CoreKind) -> Result<Option<CatalogEndpoint<CoreVersionList>>> {
        Ok(Some(core_versions_for(&self.endpoints, kind)?))
    }

    fn core_builds(
        &self,
        kind: CoreKind,
        mc: &str,
    ) -> Result<Option<CatalogEndpoint<Vec<CoreBuildEntry>>>> {
        core_builds_for(&self.endpoints, kind, mc)
    }

    fn purpur_builds(&self, mc: &str) -> Result<Option<CatalogEndpoint<PurpurBuildList>>> {
        Ok(Some(purpur::official_builds_endpoint(&self.endpoints, mc)?))
    }

    fn purpur_build_detail(
        &self,
        mc: &str,
        build: &str,
    ) -> Result<Option<CatalogEndpoint<PurpurBuildDetail>>> {
        Ok(Some(purpur::official_build_detail_endpoint(
            &self.endpoints,
            mc,
            build,
        )?))
    }

    fn velocity_versions(&self) -> Result<Option<CatalogEndpoint<CoreVersionList>>> {
        Ok(Some(velocity::official_versions_endpoint(&self.endpoints)?))
    }

    fn velocity_builds(
        &self,
        version: &str,
    ) -> Result<Option<CatalogEndpoint<Vec<CoreBuildEntry>>>> {
        Ok(Some(velocity::official_builds_endpoint(
            &self.endpoints,
            version,
        )?))
    }
}

fn core_versions_for(
    endpoints: &OfficialEndpoints,
    kind: CoreKind,
) -> Result<CatalogEndpoint<CoreVersionList>> {
    match kind {
        CoreKind::Paper | CoreKind::Folia => papermc::official_versions_endpoint(endpoints, kind),
        CoreKind::Purpur => purpur::official_versions_endpoint(endpoints),
        CoreKind::Leaves => leaves::official_versions_endpoint(endpoints),
    }
}

fn core_builds_for(
    endpoints: &OfficialEndpoints,
    kind: CoreKind,
    mc: &str,
) -> Result<Option<CatalogEndpoint<Vec<CoreBuildEntry>>>> {
    match kind {
        CoreKind::Paper | CoreKind::Folia => {
            Ok(Some(papermc::official_builds_endpoint(endpoints, kind, mc)?))
        }
        CoreKind::Leaves => Ok(Some(leaves::official_builds_endpoint(endpoints, mc)?)),
        CoreKind::Purpur => Ok(None),
    }
}
