//! Sequential self-contained backup verification, continuing after independent backup failures.

use super::{Progress, VerifiedBackup};
use crate::operations::stream::blocking_stream;
use anyhow::{Context, Result};
use kacco_exec::{
    error::PortableError,
    operation::{Operation, StreamingOutput},
};
use kacco_lib::local::mcmod::backup;
use serde::{Deserialize, Serialize};
use std::{num::NonZeroUsize, path::PathBuf};

pub struct Verify;
impl Operation for Verify {
    const ID: &'static str = "mod.backup.verify";
    type Input = VerifyInput;
    type Output = StreamingOutput<VerifyEvent>;
    async fn run(input: Self::Input) -> Result<Self::Output> {
        let parallelism = input
            .parallelism
            .unwrap_or_else(|| crate::config::current().runtime.default_parallelism());
        Ok(blocking_stream(move |sender| {
            let mut failed = 0;
            for path in input.backups {
                sender.checkpoint()?;
                let result = backup::verify(&path, parallelism, |event| {
                    sender.send(VerifyEvent::Progress(event.into()))
                })
                .with_context(|| format!("failed to verify backup {path:?}"));
                if result.is_err() {
                    failed += 1;
                }
                sender.send(VerifyEvent::Item {
                    path,
                    result: result.map(|value| (&value).into()).map_err(Into::into),
                })?;
            }
            sender.send(VerifyEvent::Finished { failed })
        }))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct VerifyInput {
    pub backups: Vec<PathBuf>,
    /// `None` resolves to Host `backend/runtime.toml` `[execution].parallelism`.
    #[serde(default)]
    pub parallelism: Option<NonZeroUsize>,
}
#[derive(Debug, Serialize, Deserialize)]
pub enum VerifyEvent {
    Progress(Progress),
    Item {
        path: PathBuf,
        result: Result<VerifiedBackup, PortableError>,
    },
    Finished {
        failed: usize,
    },
}
