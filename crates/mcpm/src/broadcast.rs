//! Frontend deduplication and coordinated terminal rendering for broadcast notices and warnings.

use std::{
    collections::HashSet,
    sync::{LazyLock, Mutex},
};

use kacco_exec::service::control::{BroadcastLevel, BroadcastRecord};
use kacco_rich::Role;

use crate::{
    display::{self, console::ConsoleWriter, style::OutputStyle},
    logging,
};

/// Registers the local CLI broadcast handler with the execution layer.
pub(crate) fn init() {
    kacco_exec::broadcast::set_local_handler(handle);
}

/// Deduplicates, renders, and writes a broadcast record through the coordinated console sink.
pub(crate) fn handle(record: &BroadcastRecord) {
    if !TRACKER.should_emit(record.key.as_deref()) {
        return;
    }
    if crate::output::is_json_mode() {
        let plain = display::rich::line(&record.message, &OutputStyle::plain());
        match record.level {
            kacco_exec::service::control::BroadcastLevel::Notice => {
                tracing::info!(key = ?record.key, "{plain}");
            }
            kacco_exec::service::control::BroadcastLevel::Warning => {
                tracing::warn!(key = ?record.key, "{plain}");
            }
        }
        return;
    }
    let (role, label) = match record.level {
        BroadcastLevel::Notice => (Role::Primary, "Notice:"),
        BroadcastLevel::Warning => (Role::Warning, "Warning:"),
    };
    let style = OutputStyle::stderr();
    let mut bytes = Vec::new();
    {
        let mut writer = ConsoleWriter::new(&mut bytes);
        if display::rich::labeled_block(&mut writer, role, label, &record.message, &style).is_err()
        {
            return;
        }
    }
    let _ = logging::write_console(&bytes);
}

static TRACKER: LazyLock<BroadcastTracker> = LazyLock::new(BroadcastTracker::new);

/// Process-scoped deduplication tracker for keyed broadcast records.
struct BroadcastTracker {
    seen: Mutex<HashSet<String>>,
}

impl BroadcastTracker {
    fn new() -> Self {
        Self {
            seen: Mutex::new(HashSet::new()),
        }
    }

    /// Returns `true` when `key` is absent or has not been emitted before.
    fn should_emit(&self, key: Option<&str>) -> bool {
        let Some(key) = key else {
            return true;
        };
        let mut seen = self.seen.lock().unwrap_or_else(|error| error.into_inner());
        seen.insert(key.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use kacco_exec::service::control::{BroadcastLevel, BroadcastRecord};
    use kacco_rich::rich;

    use super::{BroadcastTracker, handle};
    use crate::logging;

    #[test]
    fn tracker_deduplicates_keys_and_buffers_while_console_paused() {
        let tracker = BroadcastTracker::new();
        assert!(tracker.should_emit(Some("mirror:a")));
        assert!(!tracker.should_emit(Some("mirror:a")));
        assert!(tracker.should_emit(Some("mirror:b")));
        assert!(!tracker.should_emit(Some("mirror:b")));
        assert!(tracker.should_emit(None));
        assert!(tracker.should_emit(None));

        let (_redirect, mut rx) = logging::redirect_console();
        let pause = logging::pause_console();

        let record = BroadcastRecord {
            key: Some("test:pause_console_buffering".into()),
            level: BroadcastLevel::Notice,
            message: rich!("Switched to fallback mirror `example.com`."),
        };
        handle(&record);
        // Same key is deduplicated by the process tracker.
        handle(&record);

        assert!(
            rx.try_recv().is_err(),
            "broadcast output must stay buffered while pause_console is active"
        );

        drop(pause);

        let mut flushed = Vec::new();
        while let Ok((chunk, _)) = rx.try_recv() {
            flushed.extend_from_slice(&chunk);
        }
        let rendered = String::from_utf8(flushed).expect("rendered broadcast should be valid UTF-8");
        assert!(
            rendered.contains("Notice:"),
            "expected Notice label, got: {rendered:?}"
        );
        assert!(
            rendered.contains("example.com"),
            "expected message body, got: {rendered:?}"
        );
        assert_eq!(
            rendered.matches("example.com").count(),
            1,
            "duplicate keyed broadcast should render only once"
        );
    }
}
