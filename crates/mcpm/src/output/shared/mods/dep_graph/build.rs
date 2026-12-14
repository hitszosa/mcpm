//! Unified output contract for `mods dep-graph build` (`Console` and `JSON`).
//!
//! When `-o <FILE>` is given, stdout renders either a human-readable confirmation (`Console`)
//! or a compact [`json::BuildReceipt`] (`JSON`). When `-o` is omitted in `ConsoleMode::Plain`
//! or `--json`, [`write_snapshot`] streams the backend's versioned (`format_version: 2`)
//! graph snapshot verbatim as the sole documented storage-format pass-through exception.

use std::{
    io::{self, Write},
    path::Path,
};

use anyhow::Result;
use kacco::operations::mods::dep_graph::write_export;

use crate::{
    display::size::size,
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

/// Supported output modes for `mods dep-graph build` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified output model for `mods dep-graph build -o <FILE>` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) path: &'a Path,
    pub(crate) bytes: usize,
    pub(crate) identification_failures: usize,
}

/// Stable JSON wire specification for `mods dep-graph build -o <FILE> --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Compact write receipt emitted when `-o <FILE>` is combined with `--json`.
        pub(crate) struct BuildReceipt {
            output: String,
            bytes: usize,
            identification_failures: usize,
        }
    }

    impl JsonOutput for BuildReceipt {}
}

impl ToJson for Output<'_> {
    type Spec = json::BuildReceipt;

    fn to_json(&self) -> Self::Spec {
        json::BuildReceipt {
            output: self.path.to_string_lossy().into_owned(),
            bytes: self.bytes,
            identification_failures: self.identification_failures,
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        writeln!(
            out,
            "{} {} ({})",
            style.success("Wrote dependency graph to"),
            style.primary(self.path.to_string_lossy()),
            size(self.bytes as u128, &style),
        )
    }
}

/// Writes the backend's versioned (`format_version: 2`) graph snapshot bytes verbatim to `out`,
/// ensuring a single trailing newline.
///
/// This is the sole documented exception where backend storage bytes are passed through without
/// frontend re-encoding, guaranteeing byte-for-byte parity with `-o <FILE>`.
pub(crate) fn write_snapshot(snapshot: &[u8], out: &mut impl Write) -> Result<()> {
    write_export(snapshot, &mut *out)?;
    if !snapshot.ends_with(b"\n") {
        writeln!(out)?;
    }
    Ok(())
}
