//! Unified arrival-ordered log journal with per-source byte quotas, loss-explicit cursors,
//! and framed binary persistence.

use crate::operations::server::shim::{
    CursorRange, Gap, LogBatch, LogChunk, LogsInput, MAX_LOG_BLOCK_BYTES, Source,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::VecDeque,
    io::{Read, Write},
    path::{Path, PathBuf},
};

/// Maximum retained bytes per source (`stdout` and `stderr` each have an independent 1 MiB quota).
const CAPACITY_PER_SOURCE: usize = MAX_LOG_BLOCK_BYTES;
/// Coalesce tiny consecutive same-source reads up to 8 KiB without changing cross-source ordering.
const MERGE_CHUNK_BYTES: usize = 8 * 1024;
const FRAMED_LOG_MAGIC: &[u8; 8] = b"MCPMLOG\x01";

pub(super) struct Buffer {
    chunks: VecDeque<LogChunk>,
    latest: u64,
    source_bytes: [usize; 2],
    capacity_per_source: usize,
    pub closed: bool,
}

impl Default for Buffer {
    fn default() -> Self {
        Self::with_capacity(CAPACITY_PER_SOURCE)
    }
}

impl Buffer {
    pub fn with_capacity(capacity_per_source: usize) -> Self {
        Self {
            chunks: VecDeque::new(),
            latest: 0,
            source_bytes: [0; 2],
            capacity_per_source: capacity_per_source.max(1024),
            closed: false,
        }
    }

    pub fn push(&mut self, source: Source, mut bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        let mut seq = self.latest;
        self.latest += bytes.len() as u64;
        if bytes.len() > self.capacity_per_source {
            let skip = bytes.len() - self.capacity_per_source;
            bytes.drain(..skip);
            seq += skip as u64;
        }
        let added = bytes.len();
        let idx = source_index(source);
        self.source_bytes[idx] += added;

        if let Some(last) = self.chunks.back_mut()
            && last.source == source
            && last.seq + last.bytes.len() as u64 == seq
            && last.bytes.len() + added <= MERGE_CHUNK_BYTES
        {
            last.bytes.extend_from_slice(&bytes);
        } else {
            self.chunks.push_back(LogChunk { seq, source, bytes });
        }

        // Enforce an independent cap per source so heavy stdout never evicts stderr.
        while self.source_bytes[idx] > self.capacity_per_source {
            let Some(pos) = self.chunks.iter().position(|chunk| chunk.source == source) else {
                break;
            };
            if let Some(evicted) = self.chunks.remove(pos) {
                self.source_bytes[idx] = self.source_bytes[idx].saturating_sub(evicted.bytes.len());
            }
        }
    }

    pub fn range(&self) -> CursorRange {
        CursorRange {
            oldest: self.chunks.front().map_or(self.latest, |chunk| chunk.seq),
            latest: self.latest,
        }
    }

    pub fn read(&self, input: &LogsInput) -> Result<LogBatch> {
        let range = self.range();
        let requested = input.cursor.unwrap_or_else(|| match input.tail {
            Some(tail) => range.latest.saturating_sub(tail as u64).max(range.oldest),
            None => range.oldest,
        });
        ensure!(
            requested <= range.latest,
            "log cursor is beyond this run's output"
        );
        let mut gap = (requested < range.oldest).then_some(Gap {
            from: requested,
            to: range.oldest,
        });
        let mut next_cursor = requested.max(range.oldest);
        let mut remaining = input.max_bytes.clamp(1, MAX_LOG_BLOCK_BYTES);
        let max_items = input.max_items.clamp(1, 128);
        let mut batch = Vec::new();

        for chunk in &self.chunks {
            let end = chunk.seq + chunk.bytes.len() as u64;
            if end <= next_cursor {
                continue;
            }
            if next_cursor < chunk.seq {
                // An internal gap exists where chunks of one source were evicted while an
                // earlier chunk from the other source remained retained.
                if !batch.is_empty() {
                    break;
                }
                gap = Some(match gap {
                    Some(existing) => Gap {
                        from: existing.from,
                        to: chunk.seq,
                    },
                    None => Gap {
                        from: next_cursor,
                        to: chunk.seq,
                    },
                });
                next_cursor = chunk.seq;
            }
            if batch.len() >= max_items || remaining == 0 {
                break;
            }
            let begin = (next_cursor - chunk.seq) as usize;
            let length = (chunk.bytes.len() - begin).min(remaining);
            batch.push(LogChunk {
                seq: next_cursor,
                source: chunk.source,
                bytes: chunk.bytes[begin..begin + length].to_vec(),
            });
            next_cursor += length as u64;
            remaining -= length;
        }

        // If all bytes at or after `next_cursor` were evicted (only possible if `chunks` is empty).
        if batch.is_empty() && next_cursor < range.latest {
            gap = Some(match gap {
                Some(existing) => Gap {
                    from: existing.from,
                    to: range.latest,
                },
                None => Gap {
                    from: next_cursor,
                    to: range.latest,
                },
            });
            next_cursor = range.latest;
        }

        Ok(LogBatch {
            batch,
            next_cursor,
            gap,
            finished: self.closed && next_cursor == range.latest,
        })
    }

    /// Writes framed chunks (`[seq:u64][source:u8][len:u32][bytes]`) before publishing the receipt.
    pub fn persist(&self, directory: &Path, run_id: &str) -> Result<()> {
        let mut file = super::private_file(&log_path(directory, run_id)?)?;
        file.write_all(FRAMED_LOG_MAGIC)?;
        for chunk in &self.chunks {
            let len = u32::try_from(chunk.bytes.len()).context("log chunk exceeds u32 length")?;
            file.write_all(&chunk.seq.to_le_bytes())?;
            file.write_all(&[encode_source(chunk.source)])?;
            file.write_all(&len.to_le_bytes())?;
            file.write_all(&chunk.bytes)?;
        }
        file.flush()?;
        file.sync_all().context("failed to sync retained log bytes")
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn restore(directory: &Path, run_id: &str, range: &CursorRange) -> Result<Self> {
        Self::restore_with_capacity(directory, run_id, range, CAPACITY_PER_SOURCE)
    }

    pub fn restore_with_capacity(
        directory: &Path,
        run_id: &str,
        range: &CursorRange,
        capacity_per_source: usize,
    ) -> Result<Self> {
        let capacity_per_source = capacity_per_source.max(1024);
        ensure!(
            range.oldest <= range.latest,
            "invalid retained log cursor range"
        );
        let path = log_path(directory, run_id)?;
        let mut file = std::fs::File::open(&path)
            .with_context(|| format!("failed to open retained log {path:?}"))?;
        let mut magic = [0u8; 8];
        file.read_exact(&mut magic)
            .context("retained log is missing framed header")?;
        ensure!(
            &magic == FRAMED_LOG_MAGIC,
            "unsupported or corrupted retained log header"
        );

        let mut chunks = VecDeque::new();
        let mut source_bytes = [0usize; 2];
        let mut prev_end = range.oldest;
        let mut header = [0u8; 13];
        loop {
            match read_exact_or_eof(&mut file, &mut header)? {
                false => break,
                true => {}
            }
            let seq = u64::from_le_bytes(header[0..8].try_into().unwrap());
            let source = decode_source(header[8])?;
            let len = u32::from_le_bytes(header[9..13].try_into().unwrap()) as usize;
            ensure!(
                len > 0 && len <= capacity_per_source,
                "invalid retained chunk length"
            );
            ensure!(
                seq >= prev_end,
                "retained log chunks are out of order or overlapping"
            );
            let end = seq
                .checked_add(len as u64)
                .context("retained log sequence overflow")?;
            ensure!(
                end <= range.latest,
                "retained log chunk exceeds receipt latest cursor"
            );
            let idx = source_index(source);
            source_bytes[idx] = source_bytes[idx]
                .checked_add(len)
                .context("retained log byte count overflow")?;
            ensure!(
                source_bytes[idx] <= capacity_per_source,
                "retained log exceeds per-source byte limit"
            );
            let mut bytes = vec![0u8; len];
            file.read_exact(&mut bytes)
                .context("retained log ended mid-chunk")?;
            chunks.push_back(LogChunk { seq, source, bytes });
            prev_end = end;
        }

        if let Some(first) = chunks.front() {
            ensure!(
                first.seq == range.oldest,
                "retained log oldest cursor does not match receipt"
            );
            ensure!(
                prev_end == range.latest,
                "retained log ended before its declared latest cursor"
            );
        } else {
            ensure!(
                range.oldest == range.latest,
                "empty retained log does not match non-empty receipt range"
            );
        }

        Ok(Self {
            chunks,
            latest: range.latest,
            source_bytes,
            capacity_per_source,
            closed: true,
        })
    }
}

fn source_index(source: Source) -> usize {
    usize::from(source == Source::Stderr)
}

fn encode_source(source: Source) -> u8 {
    match source {
        Source::Stdout => 0,
        Source::Stderr => 1,
    }
}

fn decode_source(byte: u8) -> Result<Source> {
    match byte {
        0 => Ok(Source::Stdout),
        1 => Ok(Source::Stderr),
        other => bail!("invalid retained log source tag {other}"),
    }
}

fn read_exact_or_eof(reader: &mut impl Read, buf: &mut [u8]) -> Result<bool> {
    let mut offset = 0;
    while offset < buf.len() {
        match reader.read(&mut buf[offset..]) {
            Ok(0) => {
                if offset == 0 {
                    return Ok(false);
                }
                bail!("retained log ended inside a frame header");
            }
            Ok(n) => offset += n,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error).context("failed to read retained log frame header"),
        }
    }
    Ok(true)
}

fn log_path(directory: &Path, run_id: &str) -> Result<PathBuf> {
    uuid::Uuid::parse_str(run_id).context("invalid retained log run id")?;
    Ok(directory.join(format!("logs-{run_id}.bin")))
}

/// Keep the latest published receipt's log file while removing older generated run files
/// (including legacy split `logs-<id>-stdout.bin` / `logs-<id>-stderr.bin` files).
pub(super) fn remove_obsolete(directory: &Path, retained: Option<&str>) -> Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str().and_then(|name| name.strip_prefix("logs-")) else {
            continue;
        };
        let Some((id, suffix)) = name.split_at_checked(36) else {
            continue;
        };
        if uuid::Uuid::parse_str(id).is_err() {
            continue;
        }
        let is_legacy = matches!(suffix, "-stdout.bin" | "-stderr.bin");
        let is_current = suffix == ".bin" && Some(id) != retained;
        if is_legacy || is_current {
            std::fs::remove_file(entry.path()).context("failed to remove obsolete retained log")?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::server::shim::{ShimRef, Source};

    fn input(cursor: Option<u64>, tail: Option<usize>, max_bytes: usize) -> LogsInput {
        LogsInput {
            reference: ShimRef {
                server: ".".into(),
                run_id: "test".into(),
            },
            cursor,
            tail,
            max_bytes,
            max_items: 128,
        }
    }

    #[test]
    fn tail_split_resume_and_per_source_quota_eviction_are_loss_explicit() -> Result<()> {
        let mut buffer = Buffer::default();
        buffer.push(Source::Stderr, b"ERR!".to_vec());
        buffer.push(Source::Stdout, b"abcdef".to_vec());

        // Reading across interleaved sources preserves exact arrival order.
        let first = buffer.read(&input(Some(0), None, 6))?;
        assert_eq!(first.batch.len(), 2);
        assert_eq!((first.batch[0].source, first.batch[0].bytes.as_slice()), (Source::Stderr, b"ERR!".as_slice()));
        assert_eq!((first.batch[1].source, first.batch[1].bytes.as_slice()), (Source::Stdout, b"ab".as_slice()));
        assert_eq!(first.next_cursor, 6);

        // Overflowing stdout evicts old stdout ("abcdef") while retaining earlier stderr ("ERR!").
        buffer.push(Source::Stdout, vec![b'x'; CAPACITY_PER_SOURCE]);
        let before_gap = buffer.read(&input(Some(0), None, 10))?;
        assert_eq!(before_gap.batch.len(), 1);
        assert_eq!(before_gap.batch[0].source, Source::Stderr);
        assert_eq!(before_gap.batch[0].bytes, b"ERR!");
        assert_eq!(before_gap.next_cursor, 4);
        assert!(before_gap.gap.is_none());

        // The next read reports the internal gap 4..10 where stdout was evicted.
        let across_gap = buffer.read(&input(Some(4), None, 10))?;
        assert_eq!(across_gap.gap.as_ref().map(|g| (g.from, g.to)), Some((4, 10)));
        assert_eq!(across_gap.batch[0].source, Source::Stdout);
        assert_eq!(across_gap.batch[0].seq, 10);
        assert_eq!(across_gap.next_cursor, 20);
        assert!(!across_gap.finished);

        buffer.closed = true;
        assert!(
            buffer
                .read(&input(Some(buffer.range().latest), None, 10))?
                .finished
        );
        Ok(())
    }

    #[test]
    fn framed_persist_preserves_interleaved_sources_gaps_and_rejects_corrupt_files() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let run = "00000000-0000-0000-0000-000000000001";
        let mut buffer = Buffer::default();
        buffer.push(Source::Stderr, b"early-err\n".to_vec());
        buffer.push(Source::Stdout, b"evicted\n".to_vec());
        let flood: Vec<u8> = (0..CAPACITY_PER_SOURCE)
            .map(|index| (index % 256) as u8)
            .collect();
        buffer.push(Source::Stdout, flood.clone());
        buffer.push(Source::Stderr, b"late-err\n".to_vec());
        buffer.closed = true;
        let range = buffer.range();
        buffer.persist(directory.path(), run)?;

        let loaded = Buffer::restore(directory.path(), run, &range)?;
        let first = loaded.read(&input(Some(0), None, MAX_LOG_BLOCK_BYTES))?;
        assert_eq!(first.batch.len(), 1);
        assert_eq!(first.batch[0].source, Source::Stderr);
        assert_eq!(first.batch[0].bytes, b"early-err\n");
        assert!(first.gap.is_none());

        let second = loaded.read(&input(Some(first.next_cursor), None, MAX_LOG_BLOCK_BYTES))?;
        assert_eq!(second.gap.as_ref().map(|g| (g.from, g.to)), Some((10, 18)));
        assert_eq!(second.batch[0].source, Source::Stdout);
        assert_eq!(second.batch[0].bytes, flood);

        let third = loaded.read(&input(Some(second.next_cursor), None, MAX_LOG_BLOCK_BYTES))?;
        assert_eq!(third.batch[0].source, Source::Stderr);
        assert_eq!(third.batch[0].bytes, b"late-err\n");
        assert!(third.finished);

        std::fs::write(log_path(directory.path(), run)?, b"truncated")?;
        assert!(Buffer::restore(directory.path(), run, &range).is_err());
        Ok(())
    }
}
