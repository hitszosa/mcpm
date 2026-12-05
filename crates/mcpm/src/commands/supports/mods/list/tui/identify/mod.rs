//! Adapts the Host identification stream to dynamic per-source list presentation and file-level facts.

use crate::commands::source_support::identify::Location;
use anyhow::Result;
use mcpm_backend::{
    config::MirrorOverrides,
    operations::mods::{
        identification::{QueryResult, SourceResolution},
        source::{
            Configuration, Description,
            identify::{Event, Identify, Input, Target},
        },
    },
};
use mcpm_lib::source::{FileMatch, MatchedFileRole};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
};
use tracing::Instrument;

#[derive(Clone, Debug)]
pub(super) struct ConfiguredSource {
    pub configuration: Configuration,
    pub id: String,
    pub name: String,
}

impl ConfiguredSource {
    pub(super) fn from_described(configuration: Configuration, description: Description) -> Self {
        let name = description.display_name().to_owned();
        Self {
            configuration,
            id: description.id.0,
            name,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) enum State {
    #[default]
    Queued,
    Loading,
    Matched {
        file: FileMatch,
        cached: bool,
    },
    Unmatched,
    Skipped,
    Failed {
        error: crate::diagnostics::ErrorReport,
        remote: bool,
    },
}
impl State {
    pub(super) fn details(&self, spinner: &str) -> String {
        match self {
            Self::Queued => "Waiting".into(),
            Self::Loading => format!("{spinner} Identifying…"),
            Self::Unmatched => "No match".into(),
            Self::Skipped => "Not queried".into(),
            Self::Failed { error, remote } => {
                crate::display::error::lines(error, *remote).join("\n")
            }
            Self::Matched { file, cached } => format!(
                "✓ Project ID: {} · File ID: {} · {} · {} · {} bytes · {}",
                file.reference.project.id.0,
                file.reference.id.0,
                file.filename,
                match file.role {
                    MatchedFileRole::Primary => "Primary",
                    MatchedFileRole::Additional => "Additional",
                },
                file.size,
                if *cached { "Cache" } else { "Query" },
            ),
        }
    }

    pub(super) fn for_source(
        source: &mcpm_backend::operations::mods::identification::SourceResult,
    ) -> Self {
        match &source.resolution {
            SourceResolution::Cached(file) => Self::Matched {
                file: file.clone(),
                cached: true,
            },
            SourceResolution::Queried(Some(file)) => Self::Matched {
                file: file.clone(),
                cached: false,
            },
            SourceResolution::Queried(None) => Self::Unmatched,
            SourceResolution::Failed(error) => {
                let (error, remote) = crate::diagnostics::capture(error.as_inner());
                Self::Failed { error, remote }
            }
            SourceResolution::Skipped => Self::Skipped,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Failure {
    pub error: crate::diagnostics::ErrorReport,
    pub remote: bool,
}
impl Failure {
    fn capture(error: &anyhow::Error) -> Self {
        let (error, remote) = crate::diagnostics::capture(error);
        Self { error, remote }
    }
    pub(super) fn state(&self) -> State {
        State::Failed {
            error: self.error.clone(),
            remote: self.remote,
        }
    }
}

#[derive(Debug)]
pub(super) enum Update {
    Loading {
        files: Vec<usize>,
    },
    Item {
        files: Vec<usize>,
        result: std::result::Result<Arc<QueryResult>, Failure>,
    },
    /// Transport/cancellation is lifecycle failure, not a fabricated source query result.
    Stopped {
        files: Vec<usize>,
        failure: Failure,
    },
}

/// The TUI consumes the same Host operation as the source identify command.
pub(super) fn start(
    paths: Vec<PathBuf>,
    sources: Vec<Configuration>,
    parallelism: Option<usize>,
    mirror_overrides: MirrorOverrides,
    location: Location<'_>,
) -> Result<Receiver<Update>> {
    let (sender, receiver) = channel();
    let count = paths.len();
    if count == 0 || sources.is_empty() {
        return Ok(receiver);
    }
    let executor = location.executor.clone();
    let input = Input {
        target: Target::Paths {
            paths,
            cache: location.cache.cloned(),
        },
        sources,
        force: false,
        parallelism,
        mirror_overrides,
    };
    tokio::spawn(
        async move {
            let mut completed = vec![false; count];
            let result: Result<()> = async {
                let mut stream = executor.call::<Identify>(input).await?;
                let mut done = false;
                while let Some(event) = stream.next().await.transpose()? {
                    match event {
                        Event::Prepared { diagnostics, .. } => {
                            for error in diagnostics {
                                crate::diagnostics::error(error.as_inner());
                            }
                        }
                        Event::Loading { indices } => {
                            sender.send(Update::Loading { files: indices })?
                        }
                        Event::Item { indices, result } => {
                            for &index in &indices {
                                completed[index] = true;
                            }
                            sender.send(Update::Item {
                                files: indices,
                                result: result
                                    .map(Arc::new)
                                    .map_err(|error| Failure::capture(error.as_inner())),
                            })?;
                        }
                        Event::Done(summary) => {
                            done = true;
                            tracing::debug!(
                                ?summary,
                                "Mod list received identification completion"
                            );
                        }
                    }
                }
                anyhow::ensure!(done, "missing identification completion");
                Ok(())
            }
            .await;
            if let Err(error) = result {
                crate::logging::record_error(&error);
                let _ = sender.send(Update::Stopped {
                    files: (0..count).filter(|&index| !completed[index]).collect(),
                    failure: Failure::capture(&error),
                });
            }
        }
        .in_current_span(),
    );
    Ok(receiver)
}
