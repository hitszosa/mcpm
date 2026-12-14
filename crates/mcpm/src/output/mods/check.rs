//! Output contract mirror for `mcpm-tools mods check` (`Console`, `TSV`, and `JSON`).

#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::mods::check::{
    CheckColumn as Column, MODE, Output, json::Check as Json,
};
