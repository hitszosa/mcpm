//! Output contract and Console/JSON renderers for `mcpm stash switch`.

use std::io::{self, Write};

use kacco::operations::server::stash::StashSnapshot;

use crate::output::{ConsoleMode, ModeSpec, ToConsole, ToJson};

use super::shared;

/// Supported output modes for `mcpm stash switch` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mcpm stash switch` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) stash: &'a StashSnapshot,
    pub(crate) changed: bool,
}

/// Stable JSON wire specifications for `mcpm stash switch --json`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, server::stash::shared};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object emitted by `mcpm stash switch --json`.
        pub(crate) struct Switch {
            #[serde(flatten)]
            snapshot: shared::json::StashSnapshot,
            changed: bool,
        }
    }

    impl JsonOutput for Switch {}
}

impl ToJson for Output<'_> {
    type Spec = json::Switch;

    fn to_json(&self) -> Self::Spec {
        json::Switch {
            snapshot: self.stash.to_json(),
            changed: self.changed,
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let status = if self.changed {
            "switched"
        } else {
            "unchanged"
        };
        shared::write_single_operation_console(out, mode, "switch", self.stash, status)
    }
}
