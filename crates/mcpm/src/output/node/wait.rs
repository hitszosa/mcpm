//! Output contract mirror for `mcpm node wait` (`Console` and `JSON`).

pub(crate) use crate::output::shared::managed::wait::MODE;
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::managed::wait::{Output, json::Wait as Json};
