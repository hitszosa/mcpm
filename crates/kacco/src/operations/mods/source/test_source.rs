//! Instrumented providers for offline operation and concurrency tests.

use anyhow::{Result, bail, ensure};
use async_trait::async_trait;
use kacco_lib::source::*;
use std::sync::{Arc, Mutex};
use tokio::sync::{Barrier, Notify};

pub(crate) type Calls = Arc<Mutex<Vec<(String, &'static str)>>>;

/// Forces both providers to overlap and Modrinth to finish last.
pub(crate) struct Rendezvous {
    barrier: Barrier,
    released: Notify,
}

impl Rendezvous {
    pub(crate) fn pair() -> Arc<Self> {
        Arc::new(Self {
            barrier: Barrier::new(2),
            released: Notify::new(),
        })
    }

    async fn wait(&self, source: &SourceId) {
        self.barrier.wait().await;
        if source.0 == "modrinth" {
            self.released.notified().await;
        } else {
            self.released.notify_one();
        }
    }
}

pub(crate) struct TestSource {
    pub id: SourceId,
    pub calls: Calls,
    pub fail_on: Option<&'static str>,
    pub rendezvous: Option<Arc<Rendezvous>>,
}

impl TestSource {
    fn record(&self, operation: &'static str) -> Result<()> {
        self.calls
            .lock()
            .unwrap()
            .push((self.id.0.clone(), operation));
        ensure!(
            self.fail_on != Some(operation),
            "{} {operation} unavailable",
            self.id.0
        );
        Ok(())
    }
    async fn finish_request(&self, operation: &'static str) -> Result<()> {
        if let Some(rendezvous) = &self.rendezvous {
            rendezvous.wait(&self.id).await;
        }
        self.record(operation)
    }
}

#[async_trait]
impl Source for TestSource {
    fn id(&self) -> &SourceId {
        &self.id
    }

    async fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
        self.finish_request("search").await?;
        let offset = query.offset + u64::from(self.id.0 == "curseforge");
        Ok(SearchPage {
            projects: vec![],
            offset,
            total: (self.id.0 == "curseforge").then_some(100),
        })
    }

    async fn resolve_project(&self, id_or_slug: &str) -> Result<ProjectRef> {
        self.record("resolve")?;
        Ok(ProjectRef {
            source: self.id.clone(),
            id: ProjectId(id_or_slug.into()),
        })
    }

    async fn list_files(&self, project: &ProjectRef, query: &FileQuery) -> Result<FilePage> {
        assert_eq!(project.source, self.id);
        self.record("list")?;
        Ok(FilePage {
            files: vec![],
            offset: query.offset,
            total: Some(0),
        })
    }

    async fn get_file(&self, _: &FileRef) -> Result<ProjectFile> {
        self.record("get")?;
        bail!("unexpected file request")
    }

    async fn identify_summary(&self, summary: &FileSummary) -> Result<Option<FileMatch>> {
        self.finish_request("identify").await?;
        Ok(Some(FileMatch {
            reference: FileRef {
                project: ProjectRef {
                    source: self.id.clone(),
                    id: ProjectId("project".into()),
                },
                id: FileId("file".into()),
            },
            filename: "mod.jar".into(),
            size: summary.size,
            hashes: vec![FileHash::Sha1(summary.sha1.clone())],
            role: MatchedFileRole::Primary,
        }))
    }
    async fn game_versions(&self) -> Result<Vec<String>> {
        unreachable!()
    }
    async fn get_project(&self, _: &ProjectRef) -> Result<Project> {
        unreachable!()
    }
}
