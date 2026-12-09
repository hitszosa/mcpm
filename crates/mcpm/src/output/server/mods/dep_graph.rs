//! Output contract mirror for `mcpm mods dep-graph` (`build` and `view`).

#[allow(unused_imports)] // Mirror re-exports for 1:1 command contract discoverability
pub(crate) use crate::output::shared::mods::dep_graph::{
    build::{MODE as BUILD_MODE, Output as BuildOutput, json::BuildReceipt as BuildReceiptJson},
    view::{MODE as VIEW_MODE, Output as ViewOutput, json::View as ViewJson},
};
