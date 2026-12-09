//! Shared backup verification error message and Console evidence renderer.

use std::io::{self, Write};

use kacco_lib::local::mcmod::backup::{ChecksumMismatch, VerificationError};

use crate::{
    display::{
        console::ConsoleWriter,
        size::size,
        style::{OutputStyle, text},
    },
    output::ConsoleMode,
};

/// Concise terminal diagnostic summary for backup verification errors; library Display retains full logs.
pub(crate) fn verification_message(error: &(dyn std::error::Error + 'static)) -> Option<String> {
    if let Some(failure) = error.downcast_ref::<VerificationError>() {
        Some(match failure {
            VerificationError::FileSet {
                missing,
                unexpected,
                ..
            } => format!(
                "backup file verification failed: {} missing, {} unexpected",
                missing.len(),
                unexpected.len()
            ),
            VerificationError::MissingFile { .. } => "a required backup file is missing".into(),
            VerificationError::FileSize { .. } => "backup file size verification failed".into(),
            VerificationError::FileHash { .. } => "backup file BLAKE3 verification failed".into(),
        })
    } else if error.is::<ChecksumMismatch>() {
        Some("backup manifest checksum verification failed".into())
    } else {
        None
    }
}

/// Renders indented backup verification failure details beneath a top-level Console diagnostic.
pub(crate) fn write_verification(
    out: &mut ConsoleWriter<'_>,
    error: &anyhow::Error,
    style: &OutputStyle,
) -> io::Result<()> {
    let mut fields = out.subwriter();
    write_verification_evidence(&mut fields, error, ConsoleMode::Interactive, style)
}

/// Renders structured backup verification evidence at the current Console indentation level.
pub(crate) fn write_verification_evidence(
    out: &mut ConsoleWriter<'_>,
    error: &anyhow::Error,
    mode: ConsoleMode,
    style: &OutputStyle,
) -> io::Result<()> {
    if let Some(failure) = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<VerificationError>())
    {
        match failure {
            VerificationError::FileSet {
                directory,
                missing,
                unexpected,
            } => {
                writeln!(
                    out,
                    "Directory: {}",
                    style.muted(text(&directory.to_string_lossy()))
                )?;
                for (label, files) in [("Missing files", missing), ("Unexpected files", unexpected)]
                {
                    if !files.is_empty() {
                        writeln!(
                            out,
                            "{}",
                            style.important(format!("{label} ({}):", files.len()))
                        )?;
                        let mut paths = out.subwriter();
                        for path in files {
                            writeln!(paths, "{}", style.normal(text(path)))?;
                        }
                    }
                }
            }
            VerificationError::MissingFile { path } => {
                writeln!(out, "File: {}", style.normal(text(&path.to_string_lossy())))?;
            }
            VerificationError::FileSize {
                path,
                expected,
                actual,
            } => {
                writeln!(out, "File: {}", style.normal(text(&path.to_string_lossy())))?;
                writeln!(
                    out,
                    "Expected size: {}",
                    format_size(u128::from(*expected), mode, style)
                )?;
                writeln!(
                    out,
                    "Actual size: {}",
                    format_size(u128::from(*actual), mode, style)
                )?;
            }
            VerificationError::FileHash {
                path,
                expected,
                actual,
            } => {
                writeln!(out, "File: {}", style.normal(text(&path.to_string_lossy())))?;
                writeln!(out, "Expected BLAKE3: {}", style.muted(expected))?;
                writeln!(out, "Actual BLAKE3: {}", style.muted(actual))?;
            }
        }
    } else if let Some(failure) = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<ChecksumMismatch>())
    {
        writeln!(out, "Expected checksum: {}", style.muted(failure.expected))?;
        writeln!(out, "Actual checksum: {}", style.muted(failure.actual))?;
    }
    Ok(())
}

fn format_size(bytes: u128, mode: ConsoleMode, style: &OutputStyle) -> String {
    match mode {
        ConsoleMode::Interactive => size(bytes, style),
        ConsoleMode::Plain => format!("{bytes} bytes"),
    }
}
