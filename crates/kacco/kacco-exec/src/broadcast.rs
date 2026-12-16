//! In-process broadcast hub for user-facing notices and warnings across local and remote execution.

use std::sync::{LazyLock, RwLock};

use tokio::sync::broadcast;

use crate::service::control::BroadcastRecord;

const HUB_CAPACITY: usize = 64;

static BROADCAST_HUB: LazyLock<broadcast::Sender<BroadcastRecord>> =
    LazyLock::new(|| broadcast::channel(HUB_CAPACITY).0);

static LOCAL_HANDLER: RwLock<Option<fn(&BroadcastRecord)>> = RwLock::new(None);

/// Registers the synchronous local handler invoked directly by [`emit`] in CLI mode.
pub fn set_local_handler(handler: fn(&BroadcastRecord)) {
    *LOCAL_HANDLER
        .write()
        .unwrap_or_else(|error| error.into_inner()) = Some(handler);
}

/// Subscribes to broadcast records emitted in this process.
pub fn subscribe() -> broadcast::Receiver<BroadcastRecord> {
    BROADCAST_HUB.subscribe()
}

/// Emits a broadcast record synchronously to any registered local handler and to active subscribers.
pub fn emit(record: BroadcastRecord) {
    let handler = *LOCAL_HANDLER
        .read()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(handler) = handler {
        handler(&record);
    }
    if BROADCAST_HUB.receiver_count() > 0 {
        let _ = BROADCAST_HUB.send(record);
    }
}
