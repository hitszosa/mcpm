//! Stable JSON error envelope (`stderr`) and embeddable diagnostic spec (`json::Error`).
//!
//! Completely decoupled from `crate::display` and `crate::diagnostics`; callers pass pre-flattened
//! plain-text tips so this module enforces strict downward-only output dependencies.

use std::io::{self, Write};

use kacco_exec::error::ErrorReport;

use crate::output::json::{self as gateway, ToJson};

/// Stable JSON wire specifications for diagnostic envelopes and embedded error nodes.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug, Clone)]
        #![json(serialize_only)]

        /// Top-level single-line `stderr` JSON error envelope (`{"error": ...}`).
        pub(crate) struct Envelope {
            error: Error,
        }

        /// Stable diagnostic object reused by `stderr` envelopes and embedded batch `error` fields.
        pub(crate) struct Error {
            remote: bool,
            message: String,
            causes: [String],
            branches: [Branch],
            tips: [String],
        }

        /// Nested cause branch inside [`Error::branches`] (inherits `remote` and tips from root).
        pub(crate) struct Branch {
            message: String,
            causes: [String],
            branches: [Branch],
        }
    }

    impl JsonOutput for Envelope {}
    impl JsonOutput for Error {}
}

impl json::Error {
    /// Converts a captured backend [`ErrorReport`] and pre-flattened plain tips into JSON spec.
    pub(crate) fn from_report(report: &ErrorReport, remote: bool, tips: Vec<String>) -> Self {
        Self {
            remote,
            message: report.message.trim_end_matches(['\r', '\n']).to_owned(),
            causes: report.causes.clone(),
            branches: report.branches.iter().map(branch_from_report).collect(),
            tips,
        }
    }
}

fn branch_from_report(report: &ErrorReport) -> json::Branch {
    json::Branch {
        message: report.message.trim_end_matches(['\r', '\n']).to_owned(),
        causes: report.causes.clone(),
        branches: report.branches.iter().map(branch_from_report).collect(),
    }
}

impl ToJson for clap::Error {
    type Spec = json::Error;

    fn to_json(&self) -> Self::Spec {
        if self.kind() == clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand {
            return json::Error {
                remote: false,
                message: "missing required subcommand or argument".to_owned(),
                causes: Vec::new(),
                branches: Vec::new(),
                tips: vec!["Run with '--help' for usage.".to_owned()],
            };
        }
        let plain = console::strip_ansi_codes(&self.render().to_string()).into_owned();
        let mut paragraphs = plain
            .split("\n\n")
            .map(str::trim)
            .filter(|part| !part.is_empty());
        let first = paragraphs.next().unwrap_or("");
        let first = first.strip_prefix("error:").unwrap_or(first).trim();
        let mut first_lines = first.lines();
        let message = first_lines.next().unwrap_or("").trim().to_owned();
        let mut causes: Vec<String> = first_lines
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect();
        let mut tips = Vec::new();
        for paragraph in paragraphs {
            if paragraph.starts_with("Usage:") || paragraph.starts_with("For more information,") {
                continue;
            }
            if let Some(tip) = paragraph.strip_prefix("tip:") {
                tips.push(tip.trim().to_owned());
            } else {
                causes.push(paragraph.to_owned());
            }
        }
        json::Error {
            remote: false,
            message,
            causes,
            branches: Vec::new(),
            tips,
        }
    }
}

/// Writes one compact single-line [`json::Envelope`] to `out` and flushes immediately.
pub(crate) fn write_envelope(out: &mut impl Write, error: json::Error) -> io::Result<()> {
    gateway::write_event(out, &json::Envelope { error })
}
