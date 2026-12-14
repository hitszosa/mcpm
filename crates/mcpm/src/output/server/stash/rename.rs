//! Output contract and Console/JSON renderers for `mcpm stash rename`.

use std::io::{self, Write};

use kacco::operations::server::stash::StashSnapshot;

use crate::output::{ConsoleMode, ModeSpec, ToConsole, ToJson};

use super::shared;

/// Supported output modes for `mcpm stash rename` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mcpm stash rename` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) stash: &'a StashSnapshot,
}

/// Stable JSON wire specification for `mcpm stash rename --json`.
pub(crate) mod json {
    /// Top-level JSON object emitted by `mcpm stash rename --json`.
    pub(crate) type Rename = crate::output::server::stash::shared::json::StashSnapshot;
}

impl ToJson for Output<'_> {
    type Spec = json::Rename;

    fn to_json(&self) -> Self::Spec {
        self.stash.to_json()
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        shared::write_single_operation_console(out, mode, "rename", self.stash, "renamed")
    }
}
