//! Output contract mirror for `mcpm node launch` (`TUI`/`Console`/`JSON`; `-D`: `Console`/`JSON`).

#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::managed::attach::json::AttachEvent as EventJson;
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::managed::launch::{
    ATTACH_MODE, DETACHED_MODE, Output, json::LaunchDetached as Json,
};
