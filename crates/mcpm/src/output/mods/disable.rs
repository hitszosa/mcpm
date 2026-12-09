//! Output contract mirror for `mcpm-tools mods disable` (`Console` and `JSON`).

pub(crate) use crate::output::shared::mods::disable::MODE;
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::mods::disable::{Json, Output};
