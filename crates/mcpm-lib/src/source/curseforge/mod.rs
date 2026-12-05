//! CurseForge v1 source, with configurable endpoints for compatible proxies.
//!
//! Network operations require a Tokio runtime with I/O and time enabled.

use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use async_trait::async_trait;
use reqwest::{
    Client, Method,
    header::{HeaderName, HeaderValue},
};
use serde::{Serialize, de::DeserializeOwned};
use url::Url;

use super::{
    ContentKind, Project, ProjectDescription, ProjectId, ProjectInfo, ProjectLinks, ProjectRef,
    ResolvedProject, SearchPage, SearchQuery, SearchSort, Source, SourceId,
    transport::{ApiMirrors, ApiRequest, RequestContext},
};
use crate::{
    config::DEFAULT_USER_AGENT,
    download::{DownloadOptions, DownloadSource, Downloader, MirrorHttp, OfficialEndpoints},
};

mod api;
mod catalog;
mod files;
pub use files::UnsupportedVersionQueryError;
mod identify;
mod metadata;

const MINECRAFT_GAME_ID: u32 = 432;
const MODS_CLASS_ID: u32 = 6;
const BUKKIT_PLUGINS_CLASS_ID: u32 = 5;

/// A configured CurseForge API endpoint and its source identity.
/// # Implementations
/// - [`Self::new`], [`Self::from_endpoints`], [`Self::from_downloader`], [`Self::with_endpoint`], [`Self::with_download_sources`]: configured HTTP source construction.
/// - [`Self::fetch_game_versions`]: version catalog in `catalog`.
/// - [`Self::list_project_files`], [`Self::fetch_project_file`]: file lookup in `files`.
/// - [`Self::identify_summary_file`]: digest identification in `identify`.
/// - [`Source`]: provider-independent source operations.
/// - [`std::fmt::Debug`]: credential-safe debugging.
#[derive(Clone)]
pub struct CurseForgeSource {
    id: SourceId,
    canonical_url: Url,
    direct_url: Url,
    sensitive_headers: Vec<(HeaderName, HeaderValue)>,
    mirrors: ApiMirrors,
}

impl std::fmt::Debug for CurseForgeSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CurseForgeSource")
            .field("id", &self.id)
            .field("canonical_url", &self.canonical_url)
            .field("direct_url", &self.direct_url)
            .field(
                "api_key",
                &(!self.sensitive_headers.is_empty()).then_some("[REDACTED]"),
            )
            .field("mirrors", &self.mirrors)
            .finish()
    }
}

impl CurseForgeSource {
    /// Stable content-cache namespace, independent of endpoint credentials.
    pub const IDENTIFICATION_CACHE_ID: &'static str = "curseforge";
    /// Fingerprints required by this provider, available before a client exists.
    pub const SUMMARY_REQUIREMENTS: super::SummaryRequirements = super::SummaryRequirements {
        murmur2: true,
        sha256: false,
    };

    /// Uses the official API directly with the supplied key.
    pub fn new(id: SourceId, api_key: &str) -> Result<Self> {
        let endpoints = OfficialEndpoints::default();
        let http = Arc::new(MirrorHttp::new(DownloadOptions::default(), None, None)?);
        let canonical_url = Url::parse(&endpoints.curseforge_api)?;
        Self::build(
            id,
            canonical_url.clone(),
            canonical_url,
            Some(api_key),
            endpoints.curseforge_proxy_redirect_workaround,
            ApiMirrors::direct(http),
        )
    }

    /// Builds a CurseForge source from validated [`OfficialEndpoints`], a shared [`MirrorHttp`]
    /// dispatcher, an ordered download-source chain, and an optional personal API key.
    pub fn from_endpoints(
        id: SourceId,
        endpoints: &OfficialEndpoints,
        http: Arc<MirrorHttp>,
        sources: Vec<Arc<dyn DownloadSource>>,
        api_key: Option<&str>,
    ) -> Result<Self> {
        endpoints.validate()?;
        let canonical_url = Url::parse(&endpoints.curseforge_api)?;
        let direct_url = if api_key.is_some() {
            canonical_url.clone()
        } else {
            Url::parse(&endpoints.curseforge_proxy_api)?
        };
        Self::build(
            id,
            canonical_url,
            direct_url,
            api_key,
            endpoints.curseforge_proxy_redirect_workaround,
            ApiMirrors::chain(http, sources),
        )
    }

    /// Builds a CurseForge source sharing the endpoints, HTTP dispatcher, and mirrors of `downloader`.
    pub fn from_downloader(
        id: SourceId,
        downloader: &Downloader,
        api_key: Option<&str>,
    ) -> Result<Self> {
        Self::from_endpoints(
            id,
            downloader.official(),
            Arc::clone(downloader.http()),
            downloader.sources().to_vec(),
            api_key,
        )
    }

    /// Uses a compatible API root, e.g. `https://api.curse.tools/v1/cf/`.
    /// Pass `None` for endpoints that do not require a key.
    /// Distinct configurations should receive distinct source identifiers.
    pub fn with_endpoint(
        id: SourceId,
        client: Client,
        base_url: Url,
        api_key: Option<&str>,
    ) -> Result<Self> {
        let http = Arc::new(MirrorHttp::from_client(
            client,
            Some(DEFAULT_USER_AGENT),
            None,
        ));
        Self::build(
            id,
            base_url.clone(),
            base_url,
            api_key,
            true,
            ApiMirrors::direct(http),
        )
    }

    /// Routes API requests through an ordered download-source mirror chain.
    /// Private API keys are sent only on direct upstream requests, never to third-party mirrors.
    pub fn with_download_sources(mut self, sources: Vec<Arc<dyn DownloadSource>>) -> Self {
        self.mirrors.set_sources(sources);
        self
    }

    fn build(
        id: SourceId,
        canonical_url: Url,
        direct_url: Url,
        api_key: Option<&str>,
        proxy_redirect_workaround: bool,
        mirrors: ApiMirrors,
    ) -> Result<Self> {
        let canonical_url = normalize_api_root(canonical_url, proxy_redirect_workaround)?;
        let direct_url = normalize_api_root(direct_url, proxy_redirect_workaround)?;
        let mut sensitive_headers = Vec::new();
        if let Some(key) = api_key {
            let mut value =
                HeaderValue::from_str(key).context("invalid CurseForge API key header")?;
            value.set_sensitive(true);
            sensitive_headers.push((HeaderName::from_static("x-api-key"), value));
        }
        Ok(Self {
            id,
            canonical_url,
            direct_url,
            sensitive_headers,
            mirrors,
        })
    }

    pub(super) async fn get_json<T: DeserializeOwned>(
        &self,
        path: &str,
        context: RequestContext<'_>,
    ) -> Result<T> {
        let canonical_url = self.canonical_url.join(path)?;
        let direct_url = self.direct_url.join(path)?;
        self.mirrors
            .send_json::<T, (), ()>(
                ApiRequest {
                    method: Method::GET,
                    canonical_url: &canonical_url,
                    direct_url: Some(&direct_url),
                    query: None,
                    json_body: None,
                    sensitive_headers: &self.sensitive_headers,
                },
                context,
            )
            .await
    }

    pub(super) async fn get_json_query<T: DeserializeOwned, Q: Serialize + ?Sized>(
        &self,
        path: &str,
        query: &Q,
        context: RequestContext<'_>,
    ) -> Result<T> {
        let canonical_url = self.canonical_url.join(path)?;
        let direct_url = self.direct_url.join(path)?;
        self.mirrors
            .send_json::<T, Q, ()>(
                ApiRequest {
                    method: Method::GET,
                    canonical_url: &canonical_url,
                    direct_url: Some(&direct_url),
                    query: Some(query),
                    json_body: None,
                    sensitive_headers: &self.sensitive_headers,
                },
                context,
            )
            .await
    }

    pub(super) async fn post_json<T: DeserializeOwned, B: Serialize + ?Sized>(
        &self,
        path: &str,
        body: &B,
        context: RequestContext<'_>,
    ) -> Result<T> {
        let canonical_url = self.canonical_url.join(path)?;
        let direct_url = self.direct_url.join(path)?;
        self.mirrors
            .send_json::<T, (), B>(
                ApiRequest {
                    method: Method::POST,
                    canonical_url: &canonical_url,
                    direct_url: Some(&direct_url),
                    query: None,
                    json_body: Some(body),
                    sensitive_headers: &self.sensitive_headers,
                },
                context,
            )
            .await
    }

    fn project_info(
        &self,
        project: api::Project,
        content_kind: Option<ContentKind>,
    ) -> Result<ProjectInfo> {
        match content_kind {
            Some(ContentKind::Mod) => ensure!(
                project.game_id == MINECRAFT_GAME_ID && project.class_id == Some(MODS_CLASS_ID),
                "CurseForge project is not a Minecraft mod"
            ),
            Some(ContentKind::Plugin) => ensure!(
                project.game_id == MINECRAFT_GAME_ID
                    && project.class_id == Some(BUKKIT_PLUGINS_CLASS_ID),
                "CurseForge project is not a Minecraft Bukkit plugin"
            ),
            None => ensure!(
                project.game_id == MINECRAFT_GAME_ID
                    && matches!(
                        project.class_id,
                        Some(MODS_CLASS_ID | BUKKIT_PLUGINS_CLASS_ID)
                    ),
                "CurseForge project is not a Minecraft mod or Bukkit plugin"
            ),
        }
        let (game_versions, loaders) = metadata::compatibility(&project);
        Ok(ProjectInfo {
            reference: ProjectRef {
                source: self.id.clone(),
                id: ProjectId(project.id.to_string()),
            },
            name: project.name,
            summary: project.summary,
            slug: Some(project.slug),
            categories: metadata::unique(
                project.categories.into_iter().map(|category| category.slug),
            ),
            game_versions,
            loaders,
            icon_url: project.logo.map(|logo| logo.url),
            website_url: optional_url(project.links.website_url)?,
        })
    }

    async fn fetch_raw_project(&self, project: &ProjectRef) -> Result<(u32, api::Project)> {
        ensure!(
            project.source == self.id,
            "project reference does not belong to this CurseForge source"
        );
        let id: u32 = project
            .id
            .0
            .parse()
            .context("invalid CurseForge project ID")?;
        ensure!(id > 0, "CurseForge project ID must be positive");
        let response: api::Response<api::Project> = self
            .get_json(
                &format!("mods/{id}"),
                RequestContext {
                    request_failed: "CurseForge project request failed",
                    http_error: "CurseForge project HTTP error",
                    invalid_response: "invalid CurseForge project response",
                },
            )
            .await?;
        ensure!(
            response.data.id == id,
            "CurseForge returned a different project"
        );
        Ok((id, response.data))
    }
}

#[async_trait]
impl Source for CurseForgeSource {
    fn identification_cache_id(&self) -> SourceId {
        SourceId(Self::IDENTIFICATION_CACHE_ID.to_owned())
    }

    fn id(&self) -> &SourceId {
        &self.id
    }

    async fn game_versions(&self) -> Result<Vec<String>> {
        self.fetch_game_versions().await
    }

    fn summary_requirements(&self) -> super::SummaryRequirements {
        Self::SUMMARY_REQUIREMENTS
    }

    async fn identify_summary(
        &self,
        summary: &super::FileSummary,
    ) -> Result<Option<super::FileMatch>> {
        self.identify_summary_file(summary).await
    }

    async fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
        ensure!(
            (1..=50).contains(&query.limit),
            "CurseForge search limit must be between 1 and 50"
        );
        ensure!(
            query.offset <= 10000 - u64::from(query.limit),
            "CurseForge search must remain within the first 10000 results"
        );
        let class_id = match query.content_kind {
            ContentKind::Mod => MODS_CLASS_ID,
            ContentKind::Plugin => BUKKIT_PLUGINS_CLASS_ID,
        };
        let mut params = vec![
            ("gameId", MINECRAFT_GAME_ID.to_string()),
            ("classId", class_id.to_string()),
            ("searchFilter", query.query.clone()),
            ("index", query.offset.to_string()),
            ("pageSize", query.limit.to_string()),
        ];
        ensure!(
            query.game_versions.len() <= 4,
            "CurseForge search supports at most 4 Minecraft versions"
        );
        ensure!(
            query.loaders.len() <= 5,
            "CurseForge search supports at most 5 loaders"
        );
        match query.game_versions.as_slice() {
            [] => {}
            [version] => params.push(("gameVersion", version.clone())),
            versions => params.push(("gameVersions", serde_json::to_string(versions)?)),
        }
        let loaders = match query.content_kind {
            ContentKind::Mod => query
                .loaders
                .iter()
                .map(|loader| match loader.as_str() {
                    "forge" => Ok(1),
                    "liteloader" => Ok(3),
                    "fabric" => Ok(4),
                    "quilt" => Ok(5),
                    "neoforge" => Ok(6),
                    _ => anyhow::bail!("unsupported CurseForge loader: {loader}"),
                })
                .collect::<Result<Vec<u8>>>()?,
            ContentKind::Plugin => {
                if let Some(loader) = query.loaders.first() {
                    anyhow::bail!("unsupported CurseForge plugin loader: {loader}");
                }
                Vec::new()
            }
        };
        match loaders.as_slice() {
            [] => {}
            [loader] => params.push(("modLoaderType", loader.to_string())),
            loaders => params.push(("modLoaderTypes", serde_json::to_string(loaders)?)),
        }
        let sort = match query.sort {
            SearchSort::SourceDefault => None,
            SearchSort::Downloads => Some("6"),
            SearchSort::Updated => Some("3"),
            SearchSort::Newest => {
                anyhow::bail!("CurseForge does not support sorting projects by creation time")
            }
        };
        if let Some(sort) = sort {
            params.push(("sortField", sort.to_owned()));
            params.push(("sortOrder", "desc".to_owned()));
        }
        let response: api::SearchResponse = self
            .get_json_query(
                "mods/search",
                &params,
                RequestContext {
                    request_failed: "CurseForge search request failed",
                    http_error: "CurseForge search HTTP error",
                    invalid_response: "invalid CurseForge search response",
                },
            )
            .await?;
        Ok(SearchPage {
            projects: response
                .data
                .into_iter()
                .map(|p| self.project_info(p, Some(query.content_kind)))
                .collect::<Result<_>>()?,
            offset: response.pagination.index,
            total: Some(response.pagination.total_count),
        })
    }

    async fn list_files(
        &self,
        project: &ProjectRef,
        query: &super::FileQuery,
    ) -> Result<super::FilePage> {
        self.list_project_files(project, query).await
    }

    async fn get_file(&self, file: &super::FileRef) -> Result<super::ProjectFile> {
        self.fetch_project_file(file).await
    }

    async fn resolve_project(&self, id_or_slug: &str) -> Result<ProjectRef> {
        Ok(self.resolve_project_summary(id_or_slug).await?.reference)
    }

    async fn resolve_project_summary(&self, id_or_slug: &str) -> Result<ResolvedProject> {
        if id_or_slug.bytes().all(|c| c.is_ascii_digit()) && !id_or_slug.is_empty() {
            let id: u32 = id_or_slug
                .parse()
                .context("invalid CurseForge project ID")?;
            ensure!(id > 0, "CurseForge project ID must be positive");
            return Ok(ResolvedProject {
                reference: ProjectRef {
                    source: self.id.clone(),
                    id: ProjectId(id.to_string()),
                },
                name: None,
            });
        }
        ensure!(
            !id_or_slug.is_empty()
                && id_or_slug
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'),
            "invalid CurseForge project slug"
        );
        // CurseForge slugs are scoped per classId; probe Mods first, then Bukkit Plugins.
        for (class_id, content_kind) in [
            (MODS_CLASS_ID, ContentKind::Mod),
            (BUKKIT_PLUGINS_CLASS_ID, ContentKind::Plugin),
        ] {
            let response: api::SearchResponse = self
                .get_json_query(
                    "mods/search",
                    &[
                        ("gameId", MINECRAFT_GAME_ID.to_string()),
                        ("classId", class_id.to_string()),
                        ("slug", id_or_slug.to_owned()),
                    ],
                    RequestContext {
                        request_failed: "CurseForge slug resolution failed",
                        http_error: "CurseForge slug lookup HTTP error",
                        invalid_response: "invalid CurseForge slug response",
                    },
                )
                .await?;
            if let Some(project) = response.data.into_iter().find(|p| p.slug == id_or_slug) {
                let info = self.project_info(project, Some(content_kind))?;
                return Ok(ResolvedProject {
                    reference: info.reference,
                    name: Some(info.name),
                });
            }
        }
        anyhow::bail!("CurseForge project slug not found")
    }

    async fn get_project_info(&self, project: &ProjectRef) -> Result<ProjectInfo> {
        let (_, data) = self.fetch_raw_project(project).await?;
        self.project_info(data, None)
    }

    async fn get_project(&self, project: &ProjectRef) -> Result<Project> {
        let (id, data) = self.fetch_raw_project(project).await?;
        let links = ProjectLinks {
            source_code: optional_url(data.links.source_url.clone())?,
            issues: optional_url(data.links.issues_url.clone())?,
            wiki: optional_url(data.links.wiki_url.clone())?,
            discord: None,
        };
        let info = self.project_info(data, None)?;
        let description: api::Response<String> = self
            .get_json(
                &format!("mods/{id}/description"),
                RequestContext {
                    request_failed: "CurseForge description request failed",
                    http_error: "CurseForge description HTTP error",
                    invalid_response: "invalid CurseForge description response",
                },
            )
            .await?;
        Ok(Project {
            info,
            description: Some(ProjectDescription::Html(description.data)),
            links,
        })
    }
}

fn normalize_api_root(mut url: Url, proxy_redirect_workaround: bool) -> Result<Url> {
    ensure!(
        matches!(url.scheme(), "http" | "https") && url.host_str().is_some(),
        "CurseForge API root must be an HTTP(S) URL"
    );
    ensure!(
        url.query().is_none() && url.fragment().is_none(),
        "CurseForge API root cannot contain a query or fragment"
    );
    if !url.path().ends_with('/') {
        url.set_path(&format!("{}/", url.path()));
    }
    // Curse.tools redirects the /v1/cf/ alias with HTTP 302, which turns
    // POST fingerprint requests into GET. Use its canonical API root.
    if proxy_redirect_workaround
        && url.host_str() == Some("api.curse.tools")
        && url.path() == "/v1/cf/"
    {
        url.set_path("/v1/");
    }
    Ok(url)
}

/// CurseForge represents unset links using both null and empty strings.
fn optional_url(value: Option<String>) -> Result<Option<Url>> {
    value
        .filter(|s| !s.is_empty())
        .map(|s| Url::parse(&s).context("invalid CurseForge project link"))
        .transpose()
}
