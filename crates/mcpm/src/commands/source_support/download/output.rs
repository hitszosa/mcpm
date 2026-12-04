//! Console field groups and escaped Raw TSV presentation for Mod downloads.

use std::io::Write;

use anyhow::{Context, Result};
use mcpm_backend::operations::mods::source::download::{
    DownloadedRecord, DuplicateModIdNotice, RequiredDependencyNotice,
};
use mcpm_rich::rich;

use crate::{
    display::{
        console::ConsoleWriter,
        rich::line,
        size::size,
        style::{OutputStyle, text, tsv},
    },
    terminal,
};

/// Formats completed Mod download records for Console and Raw stdout modes.
pub(super) struct Presentation<W: Write> {
    output: W,
    headers: bool,
    dry_run: bool,
    printed: bool,
}

impl<W: Write> Presentation<W> {
    pub(super) fn new(output: W, headers: bool, dry_run: bool) -> Self {
        Self {
            output,
            headers,
            dry_run,
            printed: false,
        }
    }

    pub(super) fn record(&mut self, record: &DownloadedRecord) -> Result<()> {
        if terminal::stdout_is_tty() {
            let style = OutputStyle::new();
            let mut console = ConsoleWriter::new(&mut self.output);
            if self.printed {
                writeln!(console)?;
            }
            let title = record.project_name.as_deref().unwrap_or(&record.filename);
            let dry_tag = if record.dry_run || self.dry_run {
                format!(" {}", style.warning("[dry-run]"))
            } else {
                String::new()
            };
            if let Some(version) = &record.version {
                writeln!(
                    console,
                    "{} {}{}",
                    style.primary(text(title)),
                    style.muted(format!("({})", text(version))),
                    dry_tag,
                )?;
            } else {
                writeln!(console, "{}{}", style.primary(text(title)), dry_tag)?;
            }
            let mut fields = console.subwriter();
            if record.project_name.is_some() {
                writeln!(fields, "File: {}", style.important(text(&record.filename)))?;
            }
            writeln!(
                fields,
                "Source: {} {} {}",
                style.source(&record.source.0, &text(&record.source.0)),
                text(&record.reference.project.id.0),
                style.muted(format!("@file:{}", text(&record.reference.id.0)))
            )?;
            writeln!(fields, "Size: {}", size(u128::from(record.size), &style))?;
            writeln!(
                fields,
                "Path: {}",
                style.muted(text(&record.path.to_string_lossy()))
            )?;
        } else {
            if self.headers && !self.printed {
                writeln!(
                    self.output,
                    "input\tsource\tproject_id\tproject_name\tversion\tfile_id\tfilename\tsize\tpath"
                )?;
            }
            writeln!(
                self.output,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                tsv(&record.input),
                tsv(&record.source.0),
                tsv(&record.reference.project.id.0),
                tsv(record.project_name.as_deref().unwrap_or("")),
                tsv(record.version.as_deref().unwrap_or("")),
                tsv(&record.reference.id.0),
                tsv(&record.filename),
                record.size,
                tsv(&record.path.to_string_lossy())
            )?;
        }
        self.printed = true;
        self.output.flush()?;
        Ok(())
    }

    pub(super) fn finish(
        &mut self,
        verb_past: &str,
        verb_noun: &str,
        succeeded: usize,
        failed: usize,
    ) -> Result<()> {
        if terminal::stdout_is_tty() {
            let style = OutputStyle::new();
            let mut console = ConsoleWriter::new(&mut self.output);
            if self.printed {
                writeln!(console)?;
            }
            let summary = match (self.dry_run, failed == 0) {
                (true, true) => rich!(
                    "[Dry run:](warning) would {verb_noun} {succeeded} mod file(s); no files were written."
                ),
                (true, false) => rich!(
                    "[Dry run:](warning) would {verb_noun} {succeeded} mod file(s); {failed} failed."
                ),
                (false, true) => rich!("[{verb_past} {succeeded} mod file(s).](success)"),
                (false, false) => {
                    rich!("[{verb_past} {succeeded} mod file(s); {failed} failed.](warning)")
                }
            };
            writeln!(console, "{}", line(&summary, &style))?;
        }
        self.output.flush()?;
        Ok(())
    }
}

/// Renders post-install required dependency hints and duplicate mod ID warnings to stderr without
/// polluting stdout or altering the command exit code.
pub(super) fn write_install_notices(
    required_dependencies: &[RequiredDependencyNotice],
    duplicate_modids: &[DuplicateModIdNotice],
    stderr: &mut impl Write,
) -> Result<()> {
    if required_dependencies.is_empty() && duplicate_modids.is_empty() {
        return Ok(());
    }
    let style = OutputStyle::stderr();
    let mut console = ConsoleWriter::new(stderr);
    if !required_dependencies.is_empty() {
        writeln!(
            console,
            "{}",
            line(
                &rich!(
                    "[Notice:](warning) upstream required dependencies were not requested in this batch:"
                ),
                &style
            )
        )?;
        let mut sub = console.subwriter();
        for dep in required_dependencies {
            let reference = format!("{}:{}", text(&dep.source.0), text(&dep.project_id));
            let by = dep
                .required_by
                .iter()
                .map(|name| text(name))
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(
                sub,
                "- {} {}",
                style.primary(reference),
                style.muted(format!("(required by {by})"))
            )?;
        }
    }
    if !duplicate_modids.is_empty() {
        if !required_dependencies.is_empty() {
            writeln!(console)?;
        }
        writeln!(
            console,
            "{}",
            line(
                &rich!(
                    "[Warning:](warning) duplicate enabled top-level mod IDs detected in `mods/`:"
                ),
                &style
            )
        )?;
        let mut sub = console.subwriter();
        for dup in duplicate_modids {
            let id = format!("{}:{}", text(&dup.loader), text(&dup.modid));
            let existing = dup
                .existing_filenames
                .iter()
                .map(|name| text(name))
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(
                sub,
                "- {} in {} also declared by {}",
                style.secondary(id),
                style.primary(text(&dup.installed_filename)),
                style.important(existing),
            )?;
        }
    }
    stderr
        .flush()
        .context("failed to flush post-install notices")
}
