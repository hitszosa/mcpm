//! Unified output contract for `mcpm-tools cache rebuild-index` (`Console` and `JSON`).

use std::io::{self, Write};

use crate::{
    display::console::ConsoleWriter,
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

/// Supported output modes for `mcpm-tools cache rebuild-index` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified output model for `mcpm-tools cache rebuild-index`.
pub(crate) struct Output {
    pub(crate) indexed: usize,
}

/// Stable JSON wire specification for `mcpm-tools cache rebuild-index --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm-tools cache rebuild-index --json`.
        pub(crate) struct RebuildIndex {
            indexed: usize,
        }
    }

    impl JsonOutput for RebuildIndex {}
}

impl ToJson for Output {
    type Spec = json::RebuildIndex;

    fn to_json(&self) -> Self::Spec {
        json::RebuildIndex {
            indexed: self.indexed,
        }
    }
}

impl ToConsole for Output {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut out = ConsoleWriter::new(out);
        writeln!(out, "Index rebuilt: {} objects", style.primary(self.indexed))
    }
}
