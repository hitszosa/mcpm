//! Output contract mirror for `mcpm-tools mods dep-graph` (`build`, `view`, and `stats`).

#[allow(unused_imports)] // Mirror re-exports for 1:1 command contract discoverability
pub(crate) use crate::output::shared::mods::dep_graph::{
    build::{MODE as BUILD_MODE, Output as BuildOutput, json::BuildReceipt as BuildReceiptJson},
    stats::{
        MODE as STATS_MODE, Output as StatsOutput, StatsColumn, json::Stats as StatsJson,
    },
    view::{MODE as VIEW_MODE, Output as ViewOutput, json::View as ViewJson},
};
