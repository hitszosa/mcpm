//! Unified output contract for `mcpm-tools cache init` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco::operations::cache::InitOutput;

use crate::{
    display::{console::ConsoleWriter, style::text},
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

/// Supported output modes for `mcpm-tools cache init` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified output model for `mcpm-tools cache init`.
pub(crate) struct Output<'a> {
    pub(crate) init: &'a InitOutput,
}

/// Stable JSON wire specification for `mcpm-tools cache init --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm-tools cache init --json`.
        pub(crate) struct Init {
            directory: String,
            version: usize,
        }
    }

    impl JsonOutput for Init {}
}

impl ToJson for Output<'_> {
    type Spec = json::Init;

    fn to_json(&self) -> Self::Spec {
        json::Init {
            directory: self.init.directory.to_string_lossy().into_owned(),
            version: self.init.version,
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut out = ConsoleWriter::new(out);
        writeln!(
            out,
            "Initialized: {} (version {})",
            style.muted(text(&self.init.directory.to_string_lossy())),
            self.init.version
        )
    }
}
