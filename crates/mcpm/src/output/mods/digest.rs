//! Output contract mirror for `mcpm-tools mods digest` (`Console`, `TSV`, and `JSON`).

pub(crate) use crate::output::shared::mods::digest::MODE;
#[allow(unused_imports)] // Mirror re-export for 1:1 command contract discoverability
pub(crate) use crate::output::shared::mods::digest::{
    DigestColumn as Column, Item, Output, Presentation, json::DigestItem as Json,
};
