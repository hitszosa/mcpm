//! Applies verified backups with the library's lazy cache fallback and staged replacement.

use super::{PublicationEvent, cache_selection};
use crate::operations::{cache::TransferPreference, stream::blocking_stream};
use anyhow::{Context, Result};
use kacco_exec::operation::{Operation, StreamingOutput};
use kacco_lib::local::{cache::mods::ModsCacheDir, mcmod::backup};
use serde::{Deserialize, Serialize};
use std::{num::NonZeroUsize, path::PathBuf};

pub struct Apply;
impl Operation for Apply {
    const ID: &'static str = "mod.backup.apply";
    type Input = ApplyInput;
    type Output = StreamingOutput<PublicationEvent>;
    async fn run(input: Self::Input) -> Result<Self::Output> {
        let backend_config = crate::config::current();
        let parallelism = input
            .parallelism
            .unwrap_or_else(|| backend_config.runtime.default_parallelism());
        let mode = input
            .mode
            .map(Into::into)
            .unwrap_or(backend_config.cache.transfer.backup_apply);
        Ok(blocking_stream(move |sender| {
            let selection =
                backend_config.resolve_cache_selection(cache_selection(input.cache_dir))?;
            let outcome = backup::apply_with_cache(
                &input.backup,
                &input.target,
                || ModsCacheDir::new(selection.path()?),
                backup::ApplyOptions {
                    mode,
                    parallelism,
                    force: input.force,
                },
                |event| match event {
                    backup::Event::BeforeCommit => sender.checkpoint(),
                    event => sender.send(PublicationEvent::Progress(event.into())),
                },
            )
            .with_context(|| {
                format!(
                    "failed to apply backup {:?} to {:?}",
                    input.backup, input.target
                )
            })?;
            sender.send(PublicationEvent::Finished {
                outcome: (&outcome).into(),
                cache: None,
            })
        }))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ApplyInput {
    pub backup: PathBuf,
    pub target: PathBuf,
    pub cache_dir: Option<PathBuf>,
    /// `None` resolves to Host `backend/cache.toml` `[transfer].backup_apply`.
    #[serde(default)]
    pub mode: Option<TransferPreference>,
    pub force: bool,
    /// `None` resolves to Host `backend/runtime.toml` `[execution].parallelism`.
    #[serde(default)]
    pub parallelism: Option<NonZeroUsize>,
}
