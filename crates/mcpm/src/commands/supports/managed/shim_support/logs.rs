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

/// Optional filter limiting which Java output streams are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SourceFilter {
    #[default]
    All,
    Stdout,
    Stderr,
}

impl SourceFilter {
    pub(crate) fn matches(self, source: Source) -> bool {
        match self {
            Self::All => true,
            Self::Stdout => source == Source::Stdout,
            Self::Stderr => source == Source::Stderr,
        }
    }
}

/// Opened unified log stream after any bounded historical tail has been buffered.
pub(crate) struct Opened {
    pub(crate) channel: StreamingOutput<LogBatch>,
    pub(crate) pending: Option<LogBatch>,
    pub(crate) history: VecDeque<(Source, Vec<u8>)>,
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
                    tail.push(chunk.source, &chunk.bytes[..end]);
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
    lines: Vec<(Source, Vec<u8>)>,
    mut on_entry: impl FnMut(Source, &[u8], bool) -> Result<()>,
) -> Result<()> {
    let mut last_by_source = [None; 2];
    for (index, (source, _)) in lines.iter().enumerate() {
        last_by_source[usize::from(*source == Source::Stderr)] = Some(index);
    }
    for (index, (source, bytes)) in lines.into_iter().enumerate() {
        let finish_after = !bytes.ends_with(b"\n")
            && last_by_source[usize::from(source == Source::Stderr)] != Some(index);
        on_entry(source, &bytes, finish_after)?;
    }
    Ok(())
}

struct Tail {
    lines: VecDeque<(Source, Vec<u8>)>,
    partial: [Vec<u8>; 2],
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
            last_partial: None,
            limit,
            omitted_lines: 0,
            filter,
        }
    }

    fn push(&mut self, source: Source, bytes: &[u8]) {
        if !self.filter.matches(source) {
            return;
        }
        let idx = usize::from(source == Source::Stderr);
        for part in bytes.split_inclusive(|byte| *byte == b'\n') {
            self.partial[idx].extend_from_slice(part);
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
        let line = std::mem::take(&mut self.partial[idx]);
        self.lines.push_back((source, line));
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
        tail.push(Source::Stdout, b"old\nfir");
        tail.push(Source::Stderr, b"warn\n");
        tail.push(Source::Stdout, b"st\r\n\xffpar");
        tail.push(Source::Stdout, b"tial");
        tail.finish();
        assert_eq!(
            tail.lines.into_iter().collect::<Vec<_>>(),
            vec![
                (Source::Stderr, b"warn\n".to_vec()),
                (Source::Stdout, b"first\r\n".to_vec()),
                (Source::Stdout, b"\xffpartial".to_vec()),
            ]
        );
    }

    #[test]
    fn source_filter_counts_only_selected_stream_lines() {
        let mut tail = Tail::new(2, SourceFilter::Stderr);
        tail.push(Source::Stderr, b"e1\n");
        tail.push(Source::Stdout, b"o1\no2\no3\n");
        tail.push(Source::Stderr, b"e2\n");
        tail.push(Source::Stderr, b"e3\n");
        tail.finish();
        assert_eq!(
            tail.lines.into_iter().collect::<Vec<_>>(),
            vec![
                (Source::Stderr, b"e2\n".to_vec()),
                (Source::Stderr, b"e3\n".to_vec()),
            ]
        );
    }
}
