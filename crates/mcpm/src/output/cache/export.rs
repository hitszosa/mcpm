//! Unified output contract for `mcpm-tools cache export` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco::operations::cache::ExportReceipt;

use crate::{
    display::{console::ConsoleWriter, style::text},
    output::{ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson},
};

/// Supported output modes for `mcpm-tools cache export` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Single streamed export receipt rendered immediately in `Console` mode.
pub(crate) struct Receipt<'a> {
    pub(crate) receipt: &'a ExportReceipt,
}

/// Complete ordered batch of export receipts for `JSON` (and batch `Console`) rendering.
pub(crate) struct Output<'a> {
    pub(crate) receipts: &'a [ExportReceipt],
}

/// Stable JSON wire specifications for `mcpm-tools cache export --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Single element of the JSON array emitted by `mcpm-tools cache export --json`.
        pub(crate) struct ExportReceipt {
            blake3: String,
            destination: String,
            method: String,
        }
    }

    impl JsonOutput for ExportReceipt {}
}

impl ToJson for Receipt<'_> {
    type Spec = json::ExportReceipt;

    fn to_json(&self) -> Self::Spec {
        json::ExportReceipt {
            blake3: self.receipt.id.to_string(),
            destination: self.receipt.destination.to_string_lossy().into_owned(),
            method: self.receipt.method.stable_label().to_owned(),
        }
    }
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::ExportReceipt>;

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
        writeln!(
            out,
            "{}  {} -> {}",
            style.primary(self.receipt.id),
            self.receipt.method.stable_label(),
            style.muted(text(&self.receipt.destination.to_string_lossy()))
        )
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
