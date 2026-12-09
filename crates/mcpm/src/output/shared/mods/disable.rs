//! Shared output contract for `mods disable` (`Console` and `JSON`).

pub(crate) use super::enable::MODE;
#[allow(unused_imports)] // Re-exported for symmetric command/mirror contract discoverability
pub(crate) use super::enable::{Outcome, Output, json::SetEnabled as Json};
