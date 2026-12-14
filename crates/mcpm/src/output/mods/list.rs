//! Output contract mirror for `mcpm-tools mods list` (`TUI`, `Console`, `TSV`, and `JSON`).

pub(crate) use crate::output::shared::mods::list::MODE;
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::mods::list::{
    ListColumn as Column, ListColumnArgs as ColumnArgs, ListRow, ListRowRecord, Output,
    json::ListItem as Json,
};
