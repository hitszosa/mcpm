//! Shared frontend log stream reader: line-bounded tail replay, cursor resume, and live follow
//! across arrival-ordered stdout and stderr chunks.

use std::collections::VecDeque;

use anyhow::Result;
use kacco::{
    operations::shim::{
        CursorRange, Gap, LogBatch, LogChunk, LogsInput, MAX_LOG_BLOCK_BYTES, ShimRef, Source,
        SubscribeLogs,
    },
    workspace::HostDomain,
};
use kacco_exec::{operation::StreamingOutput, service::Executor};

use crate::output::shared::managed::logs::SourceFilter;

/// One logical historical log line with its stream source and monotonic byte cursor span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HistoryLine {
    pub(crate) source: Source,
    pub(crate) cursor_start: u64,
    pub(crate) cursor_end: u64,
    pub(crate) bytes: Vec<u8>,
}

/// Opened unified log stream after any bounded historical tail has been buffered.
pub(crate) struct Opened {
    pub(crate) channel: StreamingOutput<LogBatch>,
    pub(crate) pending: Option<LogBatch>,
    pub(crate) history: VecDeque<HistoryLine>,
    pub(crate) history_gap: Option<Gap>,
    pub(crate) omitted_history_lines: usize,
    pub(crate) history_cursor: u64,
    pub(crate) finished: bool,
}

/// Opens the unified log channel and optionally buffers the last `lines` logical lines up to
/// `range.latest`, preserving any live bytes beyond `range.latest` in `pending`.
pub(crate) async fn open(
    executor: &Executor,
    reference: &ShimRef,
    expected_domain: Option<HostDomain>,
    cursor: Option<u64>,
    range: &CursorRange,
    lines: Option<usize>,
) -> Result<Opened> {
    open_filtered(
        executor,
        reference,
        expected_domain,
        cursor,
        range,
        lines,
        SourceFilter::All,
    )
    .await
}

/// Same as [`open`], but applies `filter` when counting retained logical lines in `Tail`.
///
/// When both `cursor` (`since_cursor`) and `lines` (`> 0`) are provided, historical replay is
/// bounded to the unseen range `cursor.min(range.latest)..range.latest`, keeping at most `lines`
/// trailing logical lines and reporting any truncated line count in [`Opened::omitted_history_lines`].
pub(crate) async fn open_filtered(
    executor: &Executor,
    reference: &ShimRef,
    expected_domain: Option<HostDomain>,
    cursor: Option<u64>,
    range: &CursorRange,
    lines: Option<usize>,
    filter: SourceFilter,
) -> Result<Opened> {
    let start = match lines {
        Some(0) => Some(range.latest),
        Some(_) => Some(cursor.map_or(range.oldest, |floor| floor.min(range.latest))),
        None => cursor,
    };
    let mut channel = executor
        .call::<SubscribeLogs>(LogsInput {
            reference: reference.clone(),
            expected_domain,
            cursor: start,
            tail: None,
            max_bytes: MAX_LOG_BLOCK_BYTES,
            max_items: 32,
        })
        .await?;
    let mut tail = Tail::new(lines.unwrap_or(0), filter);
    let mut position = start.unwrap_or(0);
    let mut pending: Option<LogBatch> = None;
    let mut history_gap: Option<Gap> = None;
    let mut finished = false;
    if lines.is_some_and(|lines| lines > 0) {
        while position < range.latest {
            let Some(batch) = channel.next().await else {
                break;
            };
            let batch = batch?;
            if let Some(gap) = &batch.gap {
                // Never glue pre-gap partial bytes onto post-gap chunks.
                tail.finish();
                if gap.from < range.latest {
                    let capped_to = gap.to.min(range.latest);
                    history_gap = Some(match history_gap {
                        Some(existing) => Gap {
                            from: existing.from,
                            to: capped_to,
                        },
                        None => Gap {
                            from: gap.from,
                            to: capped_to,
                        },
                    });
                }
            }
            let mut live = Vec::new();
            for chunk in batch.batch {
                let end = range
                    .latest
                    .saturating_sub(chunk.seq)
                    .min(chunk.bytes.len() as u64) as usize;
                if end > 0 {
                    tail.push(chunk.source, chunk.seq, &chunk.bytes[..end]);
                }
                if end < chunk.bytes.len() {
                    live.push(LogChunk {
                        seq: chunk.seq + end as u64,
                        source: chunk.source,
                        bytes: chunk.bytes[end..].to_vec(),
                    });
                }
            }
            position = batch.next_cursor;
            finished = batch.finished;
            let live_gap = batch.gap.and_then(|gap| {
                (gap.to > range.latest).then_some(Gap {
                    from: gap.from.max(range.latest),
                    to: gap.to,
                })
            });
            pending = Some(LogBatch {
                batch: live,
                next_cursor: position,
                gap: pending
                    .as_ref()
                    .and_then(|existing| existing.gap.clone())
                    .or(live_gap),
                finished: batch.finished,
            });
            if position >= range.latest || batch.finished {
                break;
            }
        }
    }
    tail.finish();
    Ok(Opened {
        channel,
        pending,
        history: tail.lines,
        history_gap,
        omitted_history_lines: tail.omitted_lines,
        history_cursor: position.min(range.latest),
        finished,
    })
}

/// Replays buffered history lines in arrival order, passing `finish_after = true` when an
/// unterminated entry is followed by another entry from the same stream.
pub(crate) fn emit_history(
    lines: Vec<HistoryLine>,
    mut on_entry: impl FnMut(&HistoryLine, bool) -> Result<()>,
) -> Result<()> {
    let mut last_by_source = [None; 2];
    for (index, line) in lines.iter().enumerate() {
        last_by_source[usize::from(line.source == Source::Stderr)] = Some(index);
    }
    for (index, line) in lines.iter().enumerate() {
        let finish_after = !line.bytes.ends_with(b"\n")
            && last_by_source[usize::from(line.source == Source::Stderr)] != Some(index);
        on_entry(line, finish_after)?;
    }
    Ok(())
}

struct Tail {
    lines: VecDeque<HistoryLine>,
    partial: [Vec<u8>; 2],
    partial_start: [Option<u64>; 2],
    partial_end: [u64; 2],
    last_partial: Option<Source>,
    limit: usize,
    omitted_lines: usize,
    filter: SourceFilter,
}

impl Tail {
    fn new(limit: usize, filter: SourceFilter) -> Self {
        Self {
            lines: VecDeque::new(),
            partial: [Vec::new(), Vec::new()],
            partial_start: [None, None],
            partial_end: [0, 0],
            last_partial: None,
            limit,
            omitted_lines: 0,
            filter,
        }
    }

    fn push(&mut self, source: Source, seq: u64, bytes: &[u8]) {
        if !self.filter.matches(source) {
            return;
        }
        let idx = usize::from(source == Source::Stderr);
        let mut offset = 0u64;
        for part in bytes.split_inclusive(|byte| *byte == b'\n') {
            let part_start = seq + offset;
            let part_end = part_start + part.len() as u64;
            offset += part.len() as u64;
            if self.partial_start[idx].is_none() {
                self.partial_start[idx] = Some(part_start);
            }
            self.partial[idx].extend_from_slice(part);
            self.partial_end[idx] = part_end;
            if part.ends_with(b"\n") {
                self.finish_source(source);
            } else {
                self.last_partial = Some(source);
            }
        }
    }

    fn finish_source(&mut self, source: Source) {
        let idx = usize::from(source == Source::Stderr);
        if self.partial[idx].is_empty() {
            return;
        }
        let bytes = std::mem::take(&mut self.partial[idx]);
        let cursor_start = self.partial_start[idx].take().unwrap_or(0);
        let cursor_end = self.partial_end[idx];
        self.lines.push_back(HistoryLine {
            source,
            cursor_start,
            cursor_end,
            bytes,
        });
        while self.lines.len() > self.limit {
            self.lines.pop_front();
            self.omitted_lines += 1;
        }
        if self.last_partial == Some(source) {
            self.last_partial = None;
        }
    }

    fn finish(&mut self) {
        match self.last_partial {
            Some(Source::Stdout) => {
                self.finish_source(Source::Stderr);
                self.finish_source(Source::Stdout);
            }
            _ => {
                self.finish_source(Source::Stdout);
                self.finish_source(Source::Stderr);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragments_preserve_interleaved_sources_and_unterminated_raw_bytes() {
        let mut tail = Tail::new(3, SourceFilter::All);
        tail.push(Source::Stdout, 0, b"old\nfir");
        tail.push(Source::Stderr, 7, b"warn\n");
        tail.push(Source::Stdout, 12, b"st\r\n\xffpar");
        tail.push(Source::Stdout, 20, b"tial");
        tail.finish();
        assert_eq!(
            tail.lines.into_iter().collect::<Vec<_>>(),
            vec![
                HistoryLine {
                    source: Source::Stderr,
                    cursor_start: 7,
                    cursor_end: 12,
                    bytes: b"warn\n".to_vec(),
                },
                HistoryLine {
                    source: Source::Stdout,
                    cursor_start: 4,
                    cursor_end: 16,
                    bytes: b"first\r\n".to_vec(),
                },
                HistoryLine {
                    source: Source::Stdout,
                    cursor_start: 16,
                    cursor_end: 24,
                    bytes: b"\xffpartial".to_vec(),
                },
            ]
        );
    }

    #[test]
    fn source_filter_counts_only_selected_stream_lines() {
        let mut tail = Tail::new(2, SourceFilter::Stderr);
        tail.push(Source::Stderr, 0, b"e1\n");
        tail.push(Source::Stdout, 3, b"o1\no2\no3\n");
        tail.push(Source::Stderr, 12, b"e2\n");
        tail.push(Source::Stderr, 15, b"e3\n");
        tail.finish();
        assert_eq!(
            tail.lines
                .into_iter()
                .map(|line| (line.source, line.bytes))
                .collect::<Vec<_>>(),
            vec![
                (Source::Stderr, b"e2\n".to_vec()),
                (Source::Stderr, b"e3\n".to_vec()),
            ]
        );
    }
}
