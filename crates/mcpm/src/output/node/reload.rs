//! Output contract mirror for `mcpm node reload` (`Console` and `JSON`).

pub(crate) use crate::output::shared::managed::reload::MODE;
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::managed::reload::{Output, json::Reload as Json};
