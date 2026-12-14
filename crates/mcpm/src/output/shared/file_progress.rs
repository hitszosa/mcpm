//! Shared stage-based file transfer progress wrapper for backup and stash operations.

use kacco::operations::server::stash as stash_op;
use kacco_lib::local::mcmod::backup as backup_op;

use crate::{output, progress::Progress};

/// Canonical file-operation stage shared across backup and stash progress streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileStage {
    Checksum,
    Cache,
    Verify,
    Transfer,
}

impl FileStage {
    const fn label(self) -> &'static str {
        match self {
            Self::Checksum => "Computing file checksums",
            Self::Cache => "Caching source files",
            Self::Verify => "Verifying file contents",
            Self::Transfer => "Transferring files",
        }
    }
}

impl From<backup_op::Stage> for FileStage {
    fn from(stage: backup_op::Stage) -> Self {
        match stage {
            backup_op::Stage::Checksum => Self::Checksum,
            backup_op::Stage::Cache => Self::Cache,
            backup_op::Stage::Verify => Self::Verify,
            backup_op::Stage::Transfer => Self::Transfer,
        }
    }
}

impl From<stash_op::Stage> for FileStage {
    fn from(stage: stash_op::Stage) -> Self {
        match stage {
            stash_op::Stage::Checksum => Self::Checksum,
            stash_op::Stage::Cache => Self::Cache,
            stash_op::Stage::Verify => Self::Verify,
            stash_op::Stage::Transfer => Self::Transfer,
        }
    }
}

/// Normalized progress event consumed by [`FileProgress::event`].
#[derive(Debug, Clone, Copy)]
pub(crate) enum FileProgressEvent {
    Progress {
        stage: FileStage,
        completed: usize,
        total: usize,
        restart_on_zero: bool,
    },
    Clear,
    Ignore,
}

impl From<backup_op::Event> for FileProgressEvent {
    fn from(event: backup_op::Event) -> Self {
        match event {
            backup_op::Event::Progress {
                stage,
                completed,
                total,
            } => Self::Progress {
                stage: stage.into(),
                completed,
                total,
                restart_on_zero: false,
            },
            backup_op::Event::StageDone(_) => Self::Clear,
            backup_op::Event::BeforeCommit => Self::Ignore,
        }
    }
}

impl From<stash_op::ProgressEvent> for FileProgressEvent {
    fn from(event: stash_op::ProgressEvent) -> Self {
        if event.completed == event.total {
            Self::Clear
        } else {
            Self::Progress {
                stage: event.stage.into(),
                completed: usize::try_from(event.completed).unwrap_or(usize::MAX),
                total: usize::try_from(event.total).unwrap_or(usize::MAX),
                restart_on_zero: true,
            }
        }
    }
}

/// Caller-owned terminal progress display for staged file operations, gated by [`output::progress_enabled`].
///
/// Stage transitions and [`clear`](Self::clear) release the previous bar first; dropping on an
/// error also clears the bar.
#[derive(Default)]
pub(crate) struct FileProgress(Option<(FileStage, Progress)>);

impl FileProgress {
    pub(crate) fn event(&mut self, event: impl Into<FileProgressEvent>) {
        match event.into() {
            FileProgressEvent::Progress {
                stage,
                completed,
                total,
                restart_on_zero,
            } => {
                if self.0.as_ref().map(|(current, _)| *current) != Some(stage)
                    || (restart_on_zero && completed == 0)
                {
                    self.clear();
                    if output::progress_enabled() {
                        let label = stage.label();
                        let progress = Progress::new(label, label);
                        progress.set_total(total);
                        self.0 = Some((stage, progress));
                    }
                }
                if let Some((_, progress)) = &self.0 {
                    progress.set_position(completed);
                }
            }
            FileProgressEvent::Clear => self.clear(),
            FileProgressEvent::Ignore => {}
        }
    }

    pub(crate) fn clear(&mut self) {
        self.0 = None;
    }
}
