//! Complete Host file-browser requests, including optional Server compatibility defaults.

use super::{
    Configuration, ProjectTarget, build_source_from_downloader, combine_source_errors,
    ensure_selected_source, server, validate_unique_sources,
};
use anyhow::{Context, Result};
use kacco_exec::operation::Operation;
use kacco_lib::source::{FileId, FilePage, FileQuery, FileRef, ProjectFile, ProjectRef, Source};
use serde::{Deserialize, Serialize};

// region: files

pub struct Files;
impl Operation for Files {
    const ID: &'static str = "mod.source.files";
    type Input = Input;
    type Output = Output;
    async fn run(input: Input) -> Result<Output> {
        let downloader = crate::config::current().build_downloader(&input.mirror_overrides)?;
        files(input, |configuration| {
            build_source_from_downloader(configuration, &downloader)
        })
        .await
    }
}

// endregion

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Project {
    /// Unresolved `[<source>:]<project>` target specification.
    Target(ProjectTarget),
    /// Already resolved project bound directly to its source.
    Known(ProjectRef),
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Input {
    pub sources: Vec<Configuration>,
    pub project: Project,
    pub query: FileQuery,
    pub selected: Option<String>,
    pub server: Option<server::Context>,
    #[serde(default)]
    pub mirror_overrides: crate::config::MirrorOverrides,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Output {
    pub project: ProjectRef,
    pub page: FilePage,
    pub selected: Option<ProjectFile>,
}

async fn files(
    input: Input,
    build: impl Fn(&Configuration) -> Result<Box<dyn Source>>,
) -> Result<Output> {
    let descriptions = validate_unique_sources(&input.sources)?;
    let query = async {
        let mut query = input.query;
        if let Some(context) = input.server {
            query = tokio::task::spawn_blocking(move || -> Result<_> {
                context.apply(&mut query.game_versions, &mut query.loaders)?;
                Ok(query)
            })
            .await??;
        }
        Ok::<_, anyhow::Error>(query)
    };
    let mut candidates = descriptions.iter().zip(&input.sources);
    let target = match input.project {
        Project::Known(reference) => {
            let (_, configuration) = candidates
                .find(|(d, _)| d.id == reference.source)
                .with_context(|| {
                    format!(
                        "project {:?} specifies source {:?}, which is not in the selected sources",
                        reference.id.0, reference.source.0
                    )
                })?;
            let query = query.await?;
            return fetch(
                build(configuration)?.as_ref(),
                reference,
                &query,
                input.selected,
            )
            .await;
        }
        Project::Target(target) => target,
    };
    target.validate()?;
    ensure_selected_source(
        descriptions.iter().map(|d| d.id.0.as_str()),
        target.source.as_deref(),
        &target.raw,
    )?;
    let query = query.await?;
    let mut errors = Vec::new();
    for (description, configuration) in candidates {
        if target
            .source
            .as_ref()
            .is_some_and(|id| id != &description.id.0)
        {
            continue;
        }
        let resolution = async {
            let client = build(configuration)?;
            let project = client.resolve_project(&target.project).await?;
            Ok::<_, anyhow::Error>((client, project))
        }
        .await;
        match resolution {
            Ok((client, project)) => {
                return fetch(client.as_ref(), project, &query, input.selected).await;
            }
            Err(error) => errors.push(error.context(format!(
                "source {:?} failed for {:?}",
                description.id.0, target.raw
            ))),
        }
    }
    Err(combine_source_errors(
        format!("failed to resolve project {:?}", target.raw),
        errors,
    ))
}

async fn fetch(
    source: &dyn Source,
    project: ProjectRef,
    query: &FileQuery,
    selected: Option<String>,
) -> Result<Output> {
    let selected = match selected {
        Some(id) => Some(
            source
                .get_file(&FileRef {
                    project: project.clone(),
                    id: FileId(id.clone()),
                })
                .await
                .with_context(|| format!("failed to fetch selected file {id:?}"))?,
        ),
        None => None,
    };
    let page = source.list_files(&project, query).await?;
    Ok(Output {
        project,
        page,
        selected,
    })
}

#[cfg(test)]
mod tests {
    use super::super::test_source::{Calls, TestSource};
    use super::*;
    use anyhow::ensure;
    use kacco_exec::error::CombinedError;
    use kacco_lib::source::{ProjectId, SourceId};

    fn input(target: &str) -> Input {
        Input {
            sources: vec!["modrinth".into(), "curseforge@".into()],
            project: Project::Target(target.parse().unwrap()),
            query: FileQuery {
                offset: 12,
                ..Default::default()
            },
            selected: None,
            server: None,
            mirror_overrides: Default::default(),
        }
    }

    fn builder<'a>(
        calls: &'a Calls,
        failures: &'a [(&str, &'static str)],
    ) -> impl Fn(&Configuration) -> Result<Box<dyn Source>> + 'a {
        move |config| {
            let id = config.label();
            calls.lock().unwrap().push((id.into(), "build"));
            let fail_on = failures
                .iter()
                .find(|(source, _)| *source == id)
                .map(|(_, method)| *method);
            ensure!(fail_on != Some("build"), "{id} build unavailable");
            Ok(Box::new(TestSource {
                id: SourceId(id.into()),
                calls: calls.clone(),
                fail_on,
                rendezvous: None,
            }))
        }
    }

    #[tokio::test]
    async fn falls_back_in_order_after_build_or_resolution_failure() {
        for failure in ["build", "resolve"] {
            let calls = Calls::default();
            let output = files(input("sodium"), builder(&calls, &[("modrinth", failure)]))
                .await
                .unwrap();
            assert_eq!(output.project.source.0, "curseforge");
            assert_eq!(output.page.offset, 12);
            let calls = calls.lock().unwrap();
            assert_eq!(calls.first().unwrap(), &("modrinth".into(), "build"));
            assert_eq!(
                &calls[calls.len() - 3..],
                &[
                    ("curseforge".into(), "build"),
                    ("curseforge".into(), "resolve"),
                    ("curseforge".into(), "list")
                ]
            );
        }
    }

    #[tokio::test]
    async fn explicit_and_known_projects_bind_only_to_their_provider() {
        let calls = Calls::default();
        let reference = ProjectRef {
            source: SourceId("curseforge".into()),
            id: ProjectId("238222".into()),
        };
        for project in [
            input("curseforge:238222").project,
            Project::Known(reference.clone()),
        ] {
            let mut request = input("curseforge:238222");
            request.project = project.clone();
            request.sources.truncate(1);
            request.server = Some(server::Context {
                path: "missing-server".into(),
                default_loader: true,
                default_version: true,
            });
            let error = files(request, builder(&calls, &[])).await.unwrap_err();
            assert!(error.to_string().contains("not in the selected sources"));
            assert!(calls.lock().unwrap().is_empty());

            request = input("curseforge:238222");
            request.project = project.clone();
            let output = files(request, builder(&calls, &[])).await.unwrap();
            assert_eq!(output.project, reference);
            let observed = std::mem::take(&mut *calls.lock().unwrap());
            assert!(observed.iter().all(|(source, _)| source == "curseforge"));
            assert_eq!(
                observed.iter().any(|(_, method)| *method == "resolve"),
                matches!(project, Project::Target(_))
            );
        }
    }

    #[tokio::test]
    async fn all_resolution_failures_preserve_order_and_causes() {
        let mut request = input("sodium");
        request.sources.reverse();
        let error = files(
            request,
            builder(
                &Calls::default(),
                &[("modrinth", "resolve"), ("curseforge", "resolve")],
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.to_string(), "failed to resolve project \"sodium\"");
        let branches = error.downcast_ref::<CombinedError>().unwrap().errors();
        assert_eq!(branches.len(), 2);
        for (error, source) in branches.iter().zip(["curseforge", "modrinth"]) {
            assert_eq!(
                error.to_string(),
                format!("source {source:?} failed for \"sodium\"")
            );
            assert_eq!(
                error.root_cause().to_string(),
                format!("{source} resolve unavailable")
            );
        }
    }

    #[tokio::test]
    async fn file_failure_after_resolution_stays_with_the_winner() {
        for failure in ["list", "get"] {
            let calls = Calls::default();
            let mut request = input("sodium");
            request.selected = (failure == "get").then(|| "42".into());
            let error = files(request, builder(&calls, &[("modrinth", failure)]))
                .await
                .unwrap_err();
            assert_eq!(
                error.root_cause().to_string(),
                format!("modrinth {failure} unavailable")
            );
            assert!(calls.lock().unwrap().iter().all(|(id, _)| id == "modrinth"));
        }
    }
}
