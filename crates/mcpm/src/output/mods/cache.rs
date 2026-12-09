//! Output contract mirror for `mcpm-tools mods cache` (`Console` and `JSON`).

pub(crate) use crate::output::shared::mods::cache::MODE;
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::mods::cache::{Output, json::Cache as Json};
