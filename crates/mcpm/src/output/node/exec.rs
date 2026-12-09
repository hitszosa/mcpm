//! Output contract mirror for `mcpm node exec` (`Console` and `JSON` Object / `-i` NDJSON).

#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::managed::exec::{MODE, Output, json::ExecResult as Json};
