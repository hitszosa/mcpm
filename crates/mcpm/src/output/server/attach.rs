//! Output contract mirror for `mcpm attach` (`TUI`, `Console`, and `JSON` NDJSON event stream).

#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::managed::attach::{MODE, json::AttachEvent as EventJson};
