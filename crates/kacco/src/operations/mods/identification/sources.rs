//! Operation-local lazy providers; all verified hits are collected before any miss is requested.

use super::{PreparedIdentification, QueryResult, SourceResolution, SourceResult};
use crate::{
    config::MirrorOverrides,
    operations::mods::source::{
        Configuration, Description, build_source_from_downloader, join_ordered,
    },
};
use anyhow::{Context, Result, ensure};
use kacco_exec::error::PortableError;
use kacco_lib::{
    download::Downloader,
    source::{Source, SourceId, SummaryRequirements},
};
use std::{collections::HashSet, sync::Arc};
use tokio::sync::OnceCell;

type Client = Result<Box<dyn Source>, Arc<PortableError>>;

pub(crate) struct Sources {
    sources: Vec<PlannedSource>,
    cache_ids: Vec<String>,
    requirements: SummaryRequirements,
    downloader: Downloader,
}
impl Sources {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn new(configurations: Vec<Configuration>) -> Result<Self> {
        Self::new_with_overrides(configurations, &MirrorOverrides::default())
    }

    pub(crate) fn new_with_overrides(
        configurations: Vec<Configuration>,
        mirror_overrides: &MirrorOverrides,
    ) -> Result<Self> {
        ensure!(
            !configurations.is_empty(),
            "select at least one identification source"
        );
        let downloader = crate::config::current().build_downloader(mirror_overrides)?;
        let mut known = HashSet::new();
        let mut sources = Vec::with_capacity(configurations.len());
        for configuration in configurations {
            let description = configuration
                .describe()
                .map_err(|error| Arc::new(PortableError::from(error)));
            if let Ok(description) = &description {
                ensure!(
                    known.insert(description.cache_id.0.clone()),
                    "select each identification source only once"
                );
            }
            sources.push(PlannedSource {
                configuration,
                description,
                client: OnceCell::new(),
            });
        }
        let cache_ids = sources
            .iter()
            .filter_map(|source| source.description.as_ref().ok())
            .map(|source| source.cache_id.0.clone())
            .collect();
        let requirements = SummaryRequirements {
            sha256: sources
                .iter()
                .filter_map(|source| source.description.as_ref().ok())
                .any(|source| source.requirements.sha256),
            murmur2: sources
                .iter()
                .filter_map(|source| source.description.as_ref().ok())
                .any(|source| source.requirements.murmur2),
        };
        Ok(Self {
            sources,
            cache_ids,
            requirements,
            downloader,
        })
    }
    pub(crate) fn requirements(&self) -> SummaryRequirements {
        self.requirements
    }
    pub(crate) fn cache_ids(&self) -> &[String] {
        &self.cache_ids
    }
    /// Refresh can stop source requests on the first failure without discarding later cache hits.
    pub(crate) async fn identify(
        &self,
        prepared: &PreparedIdentification,
        stop_on_error: bool,
    ) -> QueryResult {
        let mut results: Vec<_> = self
            .sources
            .iter()
            .map(|source| {
                let (id, cache_id, cached) = match &source.description {
                    Ok(description) => (
                        description.id.clone(),
                        Some(description.cache_id.clone()),
                        prepared
                            .cached
                            .get(&description.cache_id.0)
                            .and_then(|file| {
                                file.for_source(&description.id, &description.cache_id)
                            }),
                    ),
                    Err(_) => (
                        SourceId(source.configuration.label().to_owned()),
                        None,
                        None,
                    ),
                };
                SourceResult {
                    source: id,
                    cache_id,
                    resolution: cached.map_or(SourceResolution::Skipped, SourceResolution::Cached),
                }
            })
            .collect();
        let requests = self
            .sources
            .iter()
            .zip(&mut results)
            .filter(|(_, result)| !matches!(result.resolution, SourceResolution::Cached(_)))
            .map(|(source, result)| async {
                let outcome = source.identify(prepared, &self.downloader).await;
                let failed = outcome.is_err();
                result.resolution = match outcome {
                    Ok(file) => SourceResolution::Queried(file),
                    Err(error) => SourceResolution::Failed(error),
                };
                failed
            });
        if stop_on_error {
            for request in requests {
                if request.await {
                    break;
                }
            }
        } else {
            join_ordered(requests).await;
        }
        QueryResult { sources: results }
    }
}

struct PlannedSource {
    configuration: Configuration,
    description: Result<Description, Arc<PortableError>>,
    client: OnceCell<Client>,
}

impl PlannedSource {
    async fn identify(
        &self,
        prepared: &PreparedIdentification,
        downloader: &Downloader,
    ) -> Result<Option<kacco_lib::source::FileMatch>, Arc<PortableError>> {
        let description = self.description.as_ref().map_err(Arc::clone)?;
        let client = self
            .client
            .get_or_init(|| async {
                build_source_from_downloader(&self.configuration, downloader)
                    .map_err(|error| Arc::new(PortableError::from(error)))
            })
            .await
            .as_ref()
            .map_err(Arc::clone)?;
        client
            .identify_summary(&prepared.summary)
            .await
            .with_context(|| format!("source identification failed for {}", description.id.0))
            .map_err(|error| Arc::new(PortableError::from(error)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::mods::source::test_source::{Calls, Rendezvous, TestSource};
    use kacco_lib::source::FileSummary;
    use std::time::Duration;

    #[tokio::test]
    async fn identifies_misses_concurrently_in_selection_order_and_skips_cached_providers() {
        let calls = Calls::default();
        let mut prepared = PreparedIdentification {
            summary: FileSummary {
                size: 1,
                sha1: "ab".repeat(20),
                sha256: None,
                murmur2: Some(1),
            },
            cached: Default::default(),
        };
        let config = Arc::new(
            crate::config::BackendConfig::default().with_default_user_agent("kacco-test/0.1"),
        );
        for cached in [false, true] {
            let sources = crate::config::scope(Arc::clone(&config), async {
                Sources::new(vec!["modrinth".into(), "curseforge@".into()])
            })
            .await
            .unwrap();
            let rendezvous = (!cached).then(Rendezvous::pair);
            for source in &sources.sources {
                let id = source.description.as_ref().unwrap().id.clone();
                source
                    .client
                    .set(Ok(Box::new(TestSource {
                        id,
                        calls: calls.clone(),
                        fail_on: None,
                        rendezvous: rendezvous.clone(),
                    })))
                    .unwrap_or_else(|_| panic!("client already initialized"));
            }
            let result =
                tokio::time::timeout(Duration::from_secs(3), sources.identify(&prepared, false))
                    .await
                    .unwrap();
            assert_eq!(
                result
                    .sources
                    .iter()
                    .map(|s| s.source.0.as_str())
                    .collect::<Vec<_>>(),
                ["modrinth", "curseforge"]
            );
            let observed = std::mem::take(&mut *calls.lock().unwrap());
            assert!(
                matches!(result.sources[0].resolution, SourceResolution::Queried(Some(ref file)) if file.reference.project.source.0 == "modrinth")
            );
            if cached {
                assert_eq!(observed, [("modrinth".into(), "identify")]);
                assert!(matches!(
                    result.sources[1].resolution,
                    SourceResolution::Cached(_)
                ));
            } else {
                assert_eq!(
                    observed,
                    [
                        ("curseforge".into(), "identify"),
                        ("modrinth".into(), "identify")
                    ]
                );
                let SourceResolution::Queried(Some(file)) = &result.sources[1].resolution else {
                    panic!("expected provider match")
                };
                prepared.cached.insert("curseforge".into(), file.clone());
            }
        }
    }
}
