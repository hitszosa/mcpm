//! Output contract mirror for `mcpm-tools mods info` (`Console` and `JSON`; no TSV).

pub(crate) use crate::output::shared::mods::info::MODE;
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::mods::info::{
    FileConsole, Output, json::InfoFile as Json, write_json,
};
