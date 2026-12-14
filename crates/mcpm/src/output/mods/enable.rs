//! Output contract mirror for `mcpm-tools mods enable` (`Console` and `JSON`).

pub(crate) use crate::output::shared::mods::enable::MODE;
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::mods::enable::{Output, json::SetEnabled as Json};
