//! Output contract mirror for `mcpm mods install` (`Console` and `JSON`), delegating to
//! [`crate::output::shared::source::download`].

pub(crate) use crate::output::shared::source::download::{
    InstallNotices, InstallNoticesView, ItemEntry, ItemOutcome, MODE, Output, RecordView,
    SummaryView,
};
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::source::download::json::DownloadReport as Json;
