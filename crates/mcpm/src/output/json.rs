//! Single stable JSON output gateway with compile-time DTO isolation, canonical `ToJson`
//! projection trait, and multi-error folding.

use std::io::{self, Write};

use kacco_exec::error::CombinedError;
use serde::Serialize;

/// Marker trait implemented ONLY by frontend-owned stable JSON spec structs under `mod json`.
///
/// Rolling backend DTOs (`kacco::*`, `kacco_lib::*`, `kacco_exec::*`) MUST NEVER implement this
/// trait; they cross the boundary strictly via [`ToJson`].
pub(crate) trait JsonOutput: Serialize {}

impl<T: JsonOutput> JsonOutput for [T] {}
impl<T: JsonOutput> JsonOutput for Vec<T> {}
impl<T: JsonOutput + ?Sized> JsonOutput for &T {}

/// Projects a single output data model into its canonical frontend-owned JSON wire spec.
///
/// JSON specs live inside each domain module's `pub(crate) mod json { ... }` so wire schemas stay
/// explicitly typed for deserialization while the command uses one unified output data model.
pub(crate) trait ToJson {
    type Spec: JsonOutput;

    fn to_json(&self) -> Self::Spec;
}

/// Writes one compact stable JSON payload followed by `\n`.
pub(crate) fn write<T: JsonOutput + ?Sized>(out: &mut impl Write, value: &T) -> io::Result<()> {
    serde_json::to_writer(&mut *out, value).map_err(io::Error::other)?;
    out.write_all(b"\n")
}

/// Projects `value` via [`ToJson`] and writes one compact JSON line followed by `\n`.
pub(crate) fn write_value<T: ToJson + ?Sized>(out: &mut impl Write, value: &T) -> io::Result<()> {
    write(out, &value.to_json())
}

/// Writes one compact NDJSON event followed by `\n` and immediately flushes.
pub(crate) fn write_event<T: JsonOutput + ?Sized>(
    out: &mut impl Write,
    value: &T,
) -> io::Result<()> {
    write(out, value)?;
    out.flush()
}

/// Serializes one stable JSON payload into a single compact JSON line (without trailing `\n`).
#[cfg(test)]
pub(crate) fn to_line<T: JsonOutput + ?Sized>(value: &T) -> io::Result<String> {
    serde_json::to_string(value).map_err(io::Error::other)
}

/// Folds multiple diagnostics into a single `anyhow::Error` (`CombinedError` when `len >= 2`)
/// so JSON mode emits exactly one `JsonErrorEnvelope` line on `stderr`.
pub(crate) fn fold_errors(errors: Vec<anyhow::Error>) -> Option<anyhow::Error> {
    let mut iter = errors.into_iter();
    let first = iter.next()?;
    let Some(second) = iter.next() else {
        return Some(first);
    };
    let mut combined = CombinedError::new(first, second);
    for error in iter {
        combined.push(error);
    }
    Some(anyhow::Error::new(combined))
}
