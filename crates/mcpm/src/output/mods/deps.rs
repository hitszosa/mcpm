//! Output contract mirror for `mcpm-tools mods deps` (`Console`, `TSV`, and `JSON`).

pub(crate) use crate::output::shared::mods::deps::{DepsColumn as Column, MODE};
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::mods::deps::{
    FileConsole, Output, json::DepItem as Json, write_json, write_tsv_file, write_tsv_header,
};
