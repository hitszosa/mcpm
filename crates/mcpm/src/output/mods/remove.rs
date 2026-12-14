//! Output contract mirror for `mcpm-tools mods remove` (`Console` and `JSON`).

pub(crate) use crate::output::shared::mods::remove::MODE;
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::mods::remove::{Output, json::Remove as Json};
