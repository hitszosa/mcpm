//! Output contract mirror for `mcpm node logs` (`Console` and `JSON` snapshot Object / `-f` NDJSON).

#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::managed::logs::{
    MODE, Output,
    json::{LogsEvent as EventJson, LogsSnapshot as Json},
};
