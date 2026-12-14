//! Output contract and Console/JSON renderers for `mcpm stash create`.

use std::io::{self, Write};

use kacco::operations::server::stash::StashSnapshot;

use crate::output::{ConsoleMode, ModeSpec, ToConsole, ToJson};

use super::shared;

/// Supported output modes for `mcpm stash create` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mcpm stash create` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) stash: &'a StashSnapshot,
}

/// Stable JSON wire specification for `mcpm stash create --json`.
pub(crate) mod json {
    /// Top-level JSON object emitted by `mcpm stash create --json`.
    pub(crate) type Create = crate::output::server::stash::shared::json::StashSnapshot;
}

impl ToJson for Output<'_> {
    type Spec = json::Create;

    fn to_json(&self) -> Self::Spec {
        self.stash.to_json()
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        shared::write_single_operation_console(out, mode, "create", self.stash, "created")
    }
}
