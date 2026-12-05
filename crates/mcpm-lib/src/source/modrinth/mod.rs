//! Modrinth v2 source for searching Minecraft mods and plugins and retrieving project details.
//!
//! Network operations require a Tokio runtime with I/O and time enabled.

use std::sync::Arc;

use anyhow::{Result, ensure};
use async_trait::async_trait;
use reqwest::{Client, Method};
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
mod identify;

/// A configured Modrinth v2 API endpoint and its source identity.
/// # Implementations
/// - [`Self::new`], [`Self::from_endpoints`], [`Self::from_downloader`], [`Self::with_endpoint`], [`Self::with_download_sources`]: configured HTTP source construction.
/// - [`Self::fetch_game_versions`]: version catalog in `catalog`.
/// - [`Self::list_project_files`], [`Self::fetch_project_file`]: file lookup in `files`.
/// - [`Self::identify_summary_file`]: digest identification in `identify`.
/// - [`Source`]: provider-independent source operations.
#[derive(Clone, Debug)]
pub struct ModrinthSource {
    id: SourceId,
    base_url: Url,
    project_url: Url,
    mirrors: ApiMirrors,
}

impl ModrinthSource {
    /// Uses the public Modrinth v2 API directly without mirrors or authentication.
    pub fn new(id: SourceId) -> Result<Self> {
        let endpoints = OfficialEndpoints::default();
        let http = Arc::new(MirrorHttp::new(DownloadOptions::default(), None, None)?);
        Self::build(
            id,
            Url::parse(&endpoints.modrinth_api)?,
            Url::parse(&endpoints.modrinth_project_url)?,
            ApiMirrors::direct(http),
        )
    }

    /// Builds a Modrinth source from validated [`OfficialEndpoints`], a shared [`MirrorHttp`]
    /// dispatcher, and an ordered download-source chain.
    pub fn from_endpoints(
        id: SourceId,
        endpoints: &OfficialEndpoints,
        http: Arc<MirrorHttp>,
        sources: Vec<Arc<dyn DownloadSource>>,
    ) -> Result<Self> {
        endpoints.validate()?;
        Self::build(
            id,
            Url::parse(&endpoints.modrinth_api)?,
            Url::parse(&endpoints.modrinth_project_url)?,
            ApiMirrors::chain(http, sources),
        )
    }

    /// Builds a Modrinth source sharing the endpoints, HTTP dispatcher, and mirrors of `downloader`.
    pub fn from_downloader(id: SourceId, downloader: &Downloader) -> Result<Self> {
        Self::from_endpoints(
            id,
            downloader.official(),
            Arc::clone(downloader.http()),
            downloader.sources().to_vec(),
        )
    }

    /// Uses a compatible API root and a caller-configured HTTP client.
    /// Distinct configurations should receive distinct source identifiers.
    pub fn with_endpoint(id: SourceId, client: Client, base_url: Url) -> Result<Self> {
        let http = Arc::new(MirrorHttp::from_client(
            client,
            Some(DEFAULT_USER_AGENT),
            None,
        ));
        let project_url = Url::parse(&OfficialEndpoints::default().modrinth_project_url)?;
        Self::build(id, base_url, project_url, ApiMirrors::direct(http))
    }

    /// Routes API requests through an ordered download-source mirror chain.
    pub fn with_download_sources(mut self, sources: Vec<Arc<dyn DownloadSource>>) -> Self {
        self.mirrors.set_sources(sources);
        self
    }

    fn build(
        id: SourceId,
        mut base_url: Url,
        mut project_url: Url,
        mirrors: ApiMirrors,
    ) -> Result<Self> {
        ensure!(
            matches!(base_url.scheme(), "http" | "https") && base_url.host_str().is_some(),
            "Modrinth API root must be an HTTP(S) URL"
        );
        ensure!(
            base_url.query().is_none() && base_url.fragment().is_none(),
            "Modrinth API root cannot contain a query or fragment"
        );
        if !base_url.path().ends_with('/') {
            base_url.set_path(&format!("{}/", base_url.path()));
        }
        if !project_url.path().ends_with('/') {
            project_url.set_path(&format!("{}/", project_url.path()));
        }
        Ok(Self {
            id,
            base_url,
            project_url,
            mirrors,
        })
    }

    pub(super) fn url_join(&self, path: &str) -> Result<Url> {
        Ok(self.base_url.join(path)?)
    }

    pub(super) fn url_segments(&self, segments: &[&str]) -> Result<Url> {
        let mut url = self.base_url.clone();
        {
            let mut path = url
                .path_segments_mut()
                .map_err(|_| anyhow::anyhow!("Modrinth API root cannot take path segments"))?;
            path.pop_if_empty();
            for segment in segments {
                path.push(segment);
            }
        }
        Ok(url)
    }

    pub(super) async fn get_json<T: DeserializeOwned>(
        &self,
        url: &Url,
        context: RequestContext<'_>,
    ) -> Result<T> {
        self.mirrors
            .send_json::<T, (), ()>(
                ApiRequest {
                    method: Method::GET,
                    canonical_url: url,
                    direct_url: None,
                    query: None,
                    json_body: None,
                    sensitive_headers: &[],
                },
                context,
            )
            .await
    }

    pub(super) async fn get_json_query<T: DeserializeOwned, Q: Serialize + ?Sized>(
        &self,
        url: &Url,
        query: &Q,
        context: RequestContext<'_>,
    ) -> Result<T> {
        self.mirrors
            .send_json::<T, Q, ()>(
                ApiRequest {
                    method: Method::GET,
                    canonical_url: url,
                    direct_url: None,
                    query: Some(query),
                    json_body: None,
                    sensitive_headers: &[],
                },
                context,
            )
            .await
    }

    pub(super) async fn get_json_or_not_found<T: DeserializeOwned, Q: Serialize + ?Sized>(
        &self,
        url: &Url,
        query: &Q,
        context: RequestContext<'_>,
    ) -> Result<Option<T>> {
        self.mirrors
            .send_json_or_not_found::<T, Q, ()>(
                ApiRequest {
                    method: Method::GET,
                    canonical_url: url,
                    direct_url: None,
                    query: Some(query),
                    json_body: None,
                    sensitive_headers: &[],
                },
                context,
            )
            .await
    }

    fn project_info(
        &self,
        project: api::SearchHit,
        content_kind: Option<ContentKind>,
    ) -> Result<ProjectInfo> {
        match content_kind {
            Some(ContentKind::Mod) => ensure!(
                project.project_type == "mod",
                "Modrinth project is not a mod"
            ),
            Some(ContentKind::Plugin) | None => ensure!(
                matches!(project.project_type.as_str(), "mod" | "plugin"),
                "Modrinth project is not a mod or plugin"
            ),
        }
        // Use the opaque ID so website links do not depend on slug escaping.
        let mut website_url = self.project_url.clone();
        website_url
            .path_segments_mut()
            .expect("website URL is hierarchical")
            .pop_if_empty()
            .push(&project.project_id);
        Ok(ProjectInfo {
            reference: ProjectRef {
                source: self.id.clone(),
                id: ProjectId(project.project_id),
            },
            name: project.title,
            summary: project.description,
            slug: Some(project.slug),
            loaders: project
                .categories
                .iter()
                .filter(|tag| is_loader(tag))
                .cloned()
                .collect(),
            categories: project.categories,
            game_versions: project.versions,
            icon_url: project.icon_url,
            website_url: Some(website_url),
        })
    }
}

#[async_trait]
impl Source for ModrinthSource {
    fn id(&self) -> &SourceId {
        &self.id
    }

    async fn game_versions(&self) -> Result<Vec<String>> {
        self.fetch_game_versions().await
    }

    async fn identify_summary(
        &self,
        summary: &super::FileSummary,
    ) -> Result<Option<super::FileMatch>> {
        self.identify_summary_file(summary).await
    }

    async fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
        ensure!(
            (1..=100).contains(&query.limit),
            "Modrinth search limit must be between 1 and 100"
        );
        ensure!(
            query.offset <= u64::from(u32::MAX),
            "Modrinth search offset exceeds its supported range"
        );
        let facets = build_search_facets(query)?;
        let sort = match query.sort {
            SearchSort::SourceDefault => "relevance",
            SearchSort::Downloads => "downloads",
            SearchSort::Updated => "updated",
            SearchSort::Newest => "newest",
        };
        let params = [
            ("query", query.query.clone()),
            ("facets", serde_json::to_string(&facets)?),
            ("index", sort.to_owned()),
            ("offset", query.offset.to_string()),
            ("limit", query.limit.to_string()),
        ];
        let url = self.url_join("search")?;
        let response: api::SearchResponse = self
            .get_json_query(
                &url,
                &params,
                RequestContext {
                    request_failed: "Modrinth search request failed",
                    http_error: "Modrinth search HTTP error",
                    invalid_response: "invalid Modrinth search response",
                },
            )
            .await?;
        Ok(SearchPage {
            projects: response
                .hits
                .into_iter()
                .map(|p| self.project_info(p, Some(query.content_kind)))
                .collect::<Result<_>>()?,
            offset: response.offset,
            total: Some(response.total_hits),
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
        check_path_segment(id_or_slug, "Modrinth project ID or slug")?;
        let url = self.url_segments(&["project", id_or_slug])?;
        let response: api::Project = self
            .get_json(
                &url,
                RequestContext {
                    request_failed: "Modrinth project resolution failed",
                    http_error: "Modrinth project HTTP error",
                    invalid_response: "invalid Modrinth project response",
                },
            )
            .await?;
        ensure!(
            response.id == id_or_slug || response.slug == id_or_slug,
            "Modrinth returned a different project"
        );
        ensure!(
            matches!(response.project_type.as_str(), "mod" | "plugin"),
            "Modrinth project is not a mod or plugin"
        );
        Ok(ResolvedProject {
            reference: ProjectRef {
                source: self.id.clone(),
                id: ProjectId(response.id),
            },
            name: Some(response.title),
        })
    }

    async fn get_project(&self, project: &ProjectRef) -> Result<Project> {
        ensure!(
            project.source == self.id,
            "project reference does not belong to this Modrinth source"
        );
        check_path_segment(&project.id.0, "Modrinth project ID")?;
        let url = self.url_segments(&["project", &project.id.0])?;
        let response: api::Project = self
            .get_json(
                &url,
                RequestContext {
                    request_failed: "Modrinth project request failed",
                    http_error: "Modrinth project HTTP error",
                    invalid_response: "invalid Modrinth project response",
                },
            )
            .await?;
        ensure!(
            response.id == project.id.0,
            "Modrinth returned a different project"
        );
        let mut info = self.project_info(
            api::SearchHit {
                project_id: response.id,
                project_type: response.project_type,
                slug: response.slug,
                title: response.title,
                description: response.description,
                icon_url: response.icon_url,
                categories: response.categories,
                versions: response.game_versions,
            },
            None,
        )?;
        info.loaders = response.loaders;
        Ok(Project {
            info,
            description: Some(ProjectDescription::Markdown(response.body)),
            links: ProjectLinks {
                source_code: response.source_url,
                issues: response.issues_url,
                wiki: response.wiki_url,
                discord: response.discord_url,
            },
        })
    }
}

/// Validates that a Modrinth identifier is safe to place in a single URL path segment.
pub(super) fn check_path_segment(value: &str, label: &str) -> Result<()> {
    ensure!(
        !value.is_empty()
            && value != "."
            && value != ".."
            && !value.chars().any(|ch| {
                ch.is_whitespace() || ch.is_control() || matches!(ch, '/' | '\\' | '?' | '#')
            }),
        "invalid {label}"
    );
    Ok(())
}

/// Filters display loader tags out of Modrinth's mixed `categories` array; never used to reject requests.
fn is_loader(loader: &str) -> bool {
    matches!(
        loader,
        "forge"
            | "fabric"
            | "quilt"
            | "neoforge"
            | "liteloader"
            | "rift"
            | "babric"
            | "bta-babric"
            | "java-agent"
            | "legacy-fabric"
            | "modloader"
            | "nilloader"
            | "ornithe"
            | "paper"
            | "purpur"
            | "spigot"
            | "bukkit"
            | "folia"
            | "leaves"
    )
}

/// Builds Modrinth search facets without rejecting unknown non-empty loader identifiers.
fn build_search_facets(query: &SearchQuery) -> Result<Vec<Vec<String>>> {
    let project_type = match query.content_kind {
        ContentKind::Mod => "project_type:mod",
        ContentKind::Plugin => "project_type:plugin",
    };
    let mut facets = vec![vec![project_type.to_owned()]];
    if !query.game_versions.is_empty() {
        facets.push(
            query
                .game_versions
                .iter()
                .map(|version| format!("versions:{version}"))
                .collect(),
        );
    }
    ensure!(
        query.loaders.iter().all(|loader| !loader.trim().is_empty()),
        "Modrinth loader filter cannot be empty"
    );
    if !query.loaders.is_empty() {
        facets.push(
            query
                .loaders
                .iter()
                .map(|loader| format!("categories:{loader}"))
                .collect(),
        );
    }
    Ok(facets)
}
