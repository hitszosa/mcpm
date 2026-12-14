//! Unified output contract for `mcpm-tools cache import` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco::operations::cache::ImportReceipt;

use crate::{
    display::{console::ConsoleWriter, style::text},
    output::{ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson},
};

/// Supported output modes for `mcpm-tools cache import` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Single streamed import receipt rendered immediately in `Console` mode.
pub(crate) struct Receipt<'a> {
    pub(crate) receipt: &'a ImportReceipt,
}

/// Complete ordered batch of import receipts for `JSON` (and batch `Console`) rendering.
pub(crate) struct Output<'a> {
    pub(crate) receipts: &'a [ImportReceipt],
}

/// Stable JSON wire specifications for `mcpm-tools cache import --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Single element of the JSON array emitted by `mcpm-tools cache import --json`.
        pub(crate) struct ImportReceipt {
            blake3: String,
            file: String,
            published: bool,
            method: Option<String>,
        }
    }

    impl JsonOutput for ImportReceipt {}
}

impl ToJson for Receipt<'_> {
    type Spec = json::ImportReceipt;

    fn to_json(&self) -> Self::Spec {
        json::ImportReceipt {
            blake3: self.receipt.id.to_string(),
            file: self.receipt.file.to_string_lossy().into_owned(),
            published: self.receipt.published,
            method: self
                .receipt
                .method
                .map(|method| method.stable_label().to_owned()),
        }
    }
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::ImportReceipt>;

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
        let status = if self.receipt.published {
            match self.receipt.method {
                Some(method) => format!("{} ({})", style.success("added"), method.stable_label()),
                None => style.success("added"),
            }
        } else {
            style.muted("reused")
        };
        writeln!(
            out,
            "{}  {status}  {}",
            style.primary(self.receipt.id),
            style.muted(text(&self.receipt.file.to_string_lossy()))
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
