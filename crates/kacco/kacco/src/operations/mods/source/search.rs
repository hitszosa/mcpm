//! Host project search and advisory version catalogs with optional Server defaults.

use super::{
    Configuration, Description, build_source_from_downloader, build_source_with_overrides,
    join_ordered, server, validate_unique_sources,
};
use anyhow::{Context, Result};
use kacco_exec::error::PortableError;
use kacco_exec::operation::Operation;
use kacco_lib::source::{SearchPage, SearchQuery, Source, SourceId};
use serde::{Deserialize, Serialize};

// region: search

pub struct Search;
impl Operation for Search {
    const ID: &'static str = "mod.source.search";
    type Input = Input;
    type Output = Output;
    async fn run(input: Input) -> Result<Output> {
        match input {
            Input::Search {
                sources,
                mut query,
                server,
                mirror_overrides,
            } => {
                let descriptions = validate_unique_sources(&sources)?;
                let downloader = crate::config::current().build_downloader(&mirror_overrides)?;
                if let Some(context) = server {
                    query = tokio::task::spawn_blocking(move || -> Result<_> {
                        context.apply(&mut query.game_versions, &mut query.loaders)?;
                        Ok(query)
                    })
                    .await??;
                }
                Ok(Output::Search(
                    search_sources(&sources, descriptions, &query, |configuration| {
                        build_source_from_downloader(configuration, &downloader)
                    })
                    .await,
                ))
            }
            Input::Versions {
                configuration,
                mirror_overrides,
            } => Ok(Output::Versions(
                build_source_with_overrides(&configuration, &mirror_overrides)?
                    .game_versions()
                    .await?,
            )),
        }
    }
}

// endregion

#[derive(Debug, Serialize, Deserialize)]
pub enum Input {
    Search {
        sources: Vec<Configuration>,
        query: SearchQuery,
        server: Option<server::Context>,
        #[serde(default)]
        mirror_overrides: crate::config::MirrorOverrides,
    },
    Versions {
        configuration: Configuration,
        #[serde(default)]
        mirror_overrides: crate::config::MirrorOverrides,
    },
}
#[derive(Debug, Serialize, Deserialize)]
pub enum Output {
    Search(Vec<SourceSearchResult>),
    Versions(Vec<String>),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SourceSearchResult {
    pub source: SourceId,
    pub result: std::result::Result<SearchPage, PortableError>,
}

async fn search_sources(
    sources: &[Configuration],
    descriptions: Vec<Description>,
    query: &SearchQuery,
    build: impl Fn(&Configuration) -> Result<Box<dyn Source>>,
) -> Vec<SourceSearchResult> {
    let build = &build;
    join_ordered(
        sources
            .iter()
            .zip(descriptions)
            .map(|(configuration, description)| async move {
                let source = description.id;
                let result = async { build(configuration)?.search(query).await }
                    .await
                    .with_context(|| format!("source search failed for {}", source.0))
                    .map_err(PortableError::from);
                SourceSearchResult { source, result }
            }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::super::test_source::{Calls, Rendezvous, TestSource};
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn overlapping_searches_preserve_native_pages_order_and_partial_failures() {
        let sources = ["modrinth".into(), "curseforge@".into()];
        let query = SearchQuery {
            offset: 7,
            ..Default::default()
        };
        for failure in [None, Some("search"), Some("build")] {
            let calls = Calls::default();
            let rendezvous = (failure != Some("build")).then(Rendezvous::pair);
            let request = search_sources(
                &sources,
                validate_unique_sources(&sources).unwrap(),
                &query,
                |config| {
                    let fail_on = failure.filter(|_| config.label() == "curseforge");
                    anyhow::ensure!(fail_on != Some("build"), "build unavailable");
                    Ok(Box::new(TestSource {
                        id: config.describe()?.id,
                        calls: calls.clone(),
                        fail_on,
                        rendezvous: rendezvous.clone(),
                    }))
                },
            );
            let pages = tokio::time::timeout(Duration::from_secs(3), request)
                .await
                .unwrap();
            assert_eq!(
                pages
                    .iter()
                    .map(|p| p.source.0.as_str())
                    .collect::<Vec<_>>(),
                ["modrinth", "curseforge"]
            );
            let first = pages[0].result.as_ref().unwrap();
            assert_eq!((first.offset, first.total), (7, None));
            if let Some(failure) = failure {
                let error = pages[1].result.as_ref().unwrap_err().as_inner();
                assert_eq!(error.to_string(), "source search failed for curseforge");
                assert!(error.root_cause().to_string().contains(failure));
            } else {
                let second = pages[1].result.as_ref().unwrap();
                assert_eq!((second.offset, second.total), (8, Some(100)));
            }
            if rendezvous.is_some() {
                assert_eq!(calls.lock().unwrap()[0].0, "curseforge");
            }
        }
    }
}
