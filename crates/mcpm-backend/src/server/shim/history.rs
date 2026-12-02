//! Run-owned command outcomes: relative-path storage, lifetime deduplication and bounded responses.

use super::{publish, read_optional};
use crate::{
    config::{
        DEFAULT_HISTORY_MAX_BYTES as MAX_BYTES, DEFAULT_HISTORY_MAX_RESPONSES as MAX_RESPONSES,
    },
    operations::server::shim::{Channel, CommandOutcome, CommandResult, CommandStatus},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
};
pub(super) struct History {
    directory: PathBuf,
    responses: VecDeque<(PathBuf, usize)>,
    bytes: usize,
    max_bytes: usize,
    max_responses: usize,
}
impl History {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn create(directory: &Path, run_id: &str) -> Result<Self> {
        Self::create_with_limits(directory, run_id, MAX_BYTES, MAX_RESPONSES)
    }

    pub fn create_with_limits(
        directory: &Path,
        run_id: &str,
        max_bytes: usize,
        max_responses: usize,
    ) -> Result<Self> {
        let directory = directory.join(format!("commands-{run_id}"));
        std::fs::create_dir(&directory).context("failed to create command history")?;
        Ok(Self {
            directory,
            responses: VecDeque::new(),
            bytes: 0,
            max_bytes: max_bytes.max(1024),
            max_responses: max_responses.max(1),
        })
    }
    /// Returns an existing retained outcome without claiming a new ID on disk.
    pub fn find(&self, id: &str, digest: &str) -> Result<Option<CommandResult>> {
        let path = self.record_path(id);
        let Some(previous) = read_optional::<Record>(&path)? else {
            return Ok(None);
        };
        ensure!(
            previous.id == id,
            "command identifier hash collision; refusing execution"
        );
        ensure!(
            previous.digest == digest,
            "command id reused for different command text"
        );
        Ok(Some(previous.result))
    }
    /// Claims an ID before any command is sent. A retained ID can never execute again.
    pub fn prepare(&self, id: String, digest: String, initial: &CommandResult) -> Result<Prepared> {
        if let Some(previous) = self.find(&id, &digest)? {
            return Ok(Prepared::Existing(previous));
        }
        let path = self.record_path(&id);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        serde_json::to_writer(
            &mut file,
            &Record {
                id: &id,
                digest: &digest,
                result: initial,
            },
        )?;
        file.flush()?;
        Ok(Prepared::Pending(Ticket { path, id, digest }))
    }
    fn record_path(&self, id: &str) -> PathBuf {
        self.directory
            .join(format!("{}.json", blake3::hash(id.as_bytes()).to_hex()))
    }
    pub fn complete(&mut self, ticket: Ticket, result: &CommandResult) -> Result<()> {
        publish(
            &ticket.path,
            &Record {
                id: &ticket.id,
                digest: &ticket.digest,
                result,
            },
        )?;
        let bytes = result.output.as_ref().map_or(0, String::len);
        if bytes > 0 {
            self.bytes += bytes;
            self.responses.push_back((ticket.path, bytes));
        }
        while self.bytes > self.max_bytes || self.responses.len() > self.max_responses {
            let (path, bytes) = self
                .responses
                .pop_front()
                .expect("retained response exceeds limit");
            let mut previous: Record =
                read_optional(&path)?.context("retained command record is missing")?;
            previous.result = CommandResult {
                status: CommandStatus::Accepted,
                channel: Channel::Rcon,
                output: None,
                result: CommandOutcome::Unknown,
                diagnostic: Some("retained response expired; command was not replayed".into()),
            };
            publish(&path, &previous)?;
            self.bytes -= bytes;
        }
        Ok(())
    }
    pub fn remove(self) -> Result<()> {
        std::fs::remove_dir_all(&self.directory)
            .context("failed to remove completed command history")
    }
}

pub(super) enum Prepared {
    Existing(CommandResult),
    Pending(Ticket),
}
pub(super) struct Ticket {
    path: PathBuf,
    id: String,
    digest: String,
}
#[derive(Serialize, Deserialize)]
struct Record<I = String, D = String, R = CommandResult> {
    id: I,
    digest: D,
    result: R,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pending() -> CommandResult {
        CommandResult {
            status: CommandStatus::Accepted,
            channel: Channel::Rcon,
            output: None,
            result: CommandOutcome::Unknown,
            diagnostic: None,
        }
    }
    #[test]
    fn expired_output_and_pending_requests_never_become_new_commands() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut history = History::create(directory.path(), "test")?;
        let ticket = match history.prepare("same".into(), "digest".into(), &pending())? {
            Prepared::Pending(ticket) => ticket,
            _ => panic!("first request already exists"),
        };
        let Prepared::Existing(unconfirmed) =
            history.prepare("same".into(), "digest".into(), &pending())?
        else {
            panic!("pending command could replay");
        };
        assert_eq!(unconfirmed.result, CommandOutcome::Unknown);
        assert!(
            history
                .prepare("same".into(), "different".into(), &pending())
                .is_err()
        );
        let mut output = pending();
        output.output = Some("x".repeat(MAX_BYTES + 1));
        output.result = CommandOutcome::Completed;
        history.complete(ticket, &output)?;
        let Prepared::Existing(evicted) =
            history.prepare("same".into(), "digest".into(), &pending())?
        else {
            panic!("evicted command could replay");
        };
        assert_eq!(evicted.result, CommandOutcome::Unknown);
        assert!(evicted.output.is_none());
        history.remove()?;
        Ok(())
    }
}
