//! Interactive Console disambiguation and non-interactive diagnostics for multiple exact version matches.

use std::fmt::Write as _;

use anyhow::{Context, Result, anyhow};
use console::Term;
use kacco_lib::source::{ProjectFile, SourceId};

use crate::{
    commands::terminal_input,
    display::{
        size::binary,
        style::{OutputStyle, text},
    },
    output::{StableLabel, shared::error},
};

/// One download target whose exact mod version matched multiple publications on a source.
pub(super) struct AmbiguousMatch {
    pub index: usize,
    pub input: String,
    pub source: SourceId,
    pub project_name: Option<String>,
    pub version: String,
    pub candidates: Vec<ProjectFile>,
}

impl AmbiguousMatch {
    fn exact_target(&self, file: &ProjectFile) -> String {
        format!(
            "{}:{}@file:{}",
            self.source.0, file.reference.project.id.0, file.reference.id.0
        )
    }

    fn project_heading(&self) -> String {
        let project_id = self
            .candidates
            .first()
            .map(|file| file.reference.project.id.0.as_str())
            .unwrap_or(&self.input);
        match &self.project_name {
            Some(name) => format!("{} ({} / {})", text(name), text(&self.source.0), text(project_id)),
            None => format!("{} / {}", text(&self.source.0), text(project_id)),
        }
    }
}

/// Lists all identical-version candidates on Console and reads a 1-based choice from `/dev/tty` or `CONIN$`.
pub(super) fn select(item: &AmbiguousMatch) -> Result<Option<usize>> {
    let term = Term::stdout();
    let style = OutputStyle::new();
    term.write_line("")?;
    term.write_line(&format!(
        "Multiple files match version {} for {}:",
        style.secondary(text(&item.version)),
        style.primary(item.project_heading())
    ))?;
    for (index, file) in item.candidates.iter().enumerate() {
        let release = file.release_type.stable_label();
        let loaders = if file.loaders.is_empty() {
            "-".to_owned()
        } else {
            file.loaders
                .iter()
                .map(|loader| style.loader(loader, &text(loader)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let game_versions = if file.game_versions.is_empty() {
            "-".to_owned()
        } else {
            file.game_versions.join(", ")
        };
        term.write_line(&format!(
            "{}. {}",
            index + 1,
            style.primary(text(&file.filename))
        ))?;
        term.write_line(&format!("   Name: {}", text(&file.name)))?;
        term.write_line(&format!(
            "   Release: {} · Loaders: {} · MC: {} · Size: {}",
            release,
            loaders,
            text(&game_versions),
            binary(u128::from(file.size))
        ))?;
        term.write_line(&format!(
            "   Exact target: {}",
            style.code(text(&item.exact_target(file)))
        ))?;
        term.write_line("")?;
    }
    loop {
        term.write_str(&format!(
            "Select 1-{} (Enter/Esc/EOF cancels): ",
            item.candidates.len()
        ))?;
        let Some(answer) = terminal_input::read_line(&term, |ch| ch.is_ascii_digit())
            .context("failed to read mod file selection")?
        else {
            return Ok(None);
        };
        if answer.is_empty() {
            return Ok(None);
        }
        if let Ok(index) = answer.parse::<usize>()
            && (1..=item.candidates.len()).contains(&index)
        {
            return Ok(Some(index - 1));
        }
        term.write_line(
            &style.warning("Please enter a candidate number, or press Enter to cancel."),
        )?;
    }
}

/// Formats an unambiguous multi-line error for non-interactive Console callers.
pub(super) fn ambiguous_error(item: &AmbiguousMatch) -> anyhow::Error {
    let mut message = format!(
        "multiple files match version {:?} for {} (input {:?}); specify an exact file ID:",
        item.version,
        item.project_heading(),
        item.input
    );
    for (index, file) in item.candidates.iter().enumerate() {
        let release = file.release_type.stable_label();
        let loaders = if file.loaders.is_empty() {
            "-".to_owned()
        } else {
            file.loaders.join(",")
        };
        let game_versions = if file.game_versions.is_empty() {
            "-".to_owned()
        } else {
            file.game_versions.join(",")
        };
        let _ = write!(
            message,
            "\n  {}. {} ({}, loaders: {}, mc: {}, {} bytes) -> {}",
            index + 1,
            text(&file.filename),
            release,
            text(&loaders),
            text(&game_versions),
            file.size,
            text(&item.exact_target(file))
        );
    }
    anyhow!(message)
}

/// Builds a concise embedded [`error::json::Error`] for an ambiguous match inside JSON reports.
pub(super) fn ambiguous_error_json(item: &AmbiguousMatch) -> error::json::Error {
    error::json::Error {
        remote: false,
        message: format!(
            "multiple files match version {:?} for {} (input {:?})",
            item.version,
            item.project_heading(),
            item.input
        ),
        causes: Vec::new(),
        branches: Vec::new(),
        tips: vec!["Specify an exact file ID via <source>:<project>@file:<file_id>.".to_owned()],
    }
}
