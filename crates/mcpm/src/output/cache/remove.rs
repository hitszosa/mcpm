//! Unified output contract for `mcpm-tools cache remove` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco::operations::cache::RemovalReceipt;

use crate::{
    display::console::ConsoleWriter,
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

/// Supported output modes for `mcpm-tools cache remove` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Single streamed removal receipt rendered immediately in `Console` mode.
pub(crate) struct Receipt<'a> {
    pub(crate) receipt: &'a RemovalReceipt,
}

/// Complete ordered batch of removal receipts for `JSON` (and batch `Console`) rendering.
pub(crate) struct Output<'a> {
    pub(crate) receipts: &'a [RemovalReceipt],
}

/// Stable JSON wire specifications for `mcpm-tools cache remove --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Single element of the JSON array emitted by `mcpm-tools cache remove --json`.
        pub(crate) struct RemoveReceipt {
            blake3: String,
            removed: bool,
        }
    }

    impl JsonOutput for RemoveReceipt {}
}

impl ToJson for Receipt<'_> {
    type Spec = json::RemoveReceipt;

    fn to_json(&self) -> Self::Spec {
        json::RemoveReceipt {
            blake3: self.receipt.id.to_string(),
            removed: self.receipt.removed,
        }
    }
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::RemoveReceipt>;

    fn to_json(&self) -> Self::Spec {
        self.receipts
            .iter()
            .map(|receipt| Receipt { receipt }.to_json())
            .collect()
    }
}

impl ToConsole for Receipt<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut out = ConsoleWriter::new(out);
        let status = if self.receipt.removed {
            style.success("removed")
        } else {
            style.muted("not found")
        };
        writeln!(out, "{}  {status}", style.primary(self.receipt.id))
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        for receipt in self.receipts {
            Receipt { receipt }.to_console(out, mode)?;
        }
        Ok(())
    }
}
