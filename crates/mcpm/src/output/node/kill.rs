//! Output contract mirror for `mcpm node kill` (`Console` and `JSON`).

pub(crate) use crate::output::shared::managed::kill::MODE;
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::managed::kill::{Output, json::Kill as Json};
