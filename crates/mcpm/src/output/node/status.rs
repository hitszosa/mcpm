//! Output contract mirror for `mcpm node status` (`TUI` with `-d`, `Console`, `TSV`, and `JSON`).

pub(crate) use crate::output::shared::managed::status::{DYNAMIC_MODE, MODE, StatusColumn as Column};
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::managed::status::{Output, json::Status as Json};
