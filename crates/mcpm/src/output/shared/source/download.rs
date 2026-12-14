//! Shared output contract for `mods source download` and `mods install` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco::operations::mods::source::download::{
    DownloadedRecord, DuplicateModIdNotice, RequiredDependencyNotice,
};
use kacco_lib::source::{ProjectFile, SourceId};
use kacco_rich::rich;

use crate::{
    display::{
        console::ConsoleWriter,
        rich::line,
        size::size,
        style::{OutputStyle, text},
    },
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson, shared::error},
};

/// Output modes for `mods source download` and `mods install` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Stable JSON wire specifications for `mods source download --json` and `mods install --json`.
pub(crate) mod json {
    use crate::output::{
        json::JsonOutput,
        shared::{error, source::model},
    };

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mods source download --json` and `mods install --json`.
        pub(crate) struct DownloadReport {
            destination: String,
            dry_run: bool,
            summary: {
                total: usize,
                succeeded: usize,
                failed: usize,
                ambiguous: usize,
            },
            items: [Item {
                index: usize,
                input: String,
                status: #[serde(rename_all = "snake_case")] enum {
                    Completed,
                    Failed,
                    Ambiguous,
                },
                source: Option<String>,
                project_id: Option<String>,
                project_name: Option<String>,
                file_id: Option<String>,
                name: Option<String>,
                version: Option<String>,
                filename: Option<String>,
                size: Option<u64>,
                path: Option<String>,
                dry_run: bool,
                error: Option<error::json::Error>,
                candidates: Option<[Candidate {
                    file_id: String,
                    name: String,
                    filename: String,
                    release_type: model::json::ReleaseType,
                    game_versions: [String],
                    loaders: [String],
                    size: u64,
                    exact_target: String,
                }]>,
            }],
            notices: Option<{
                required_dependencies: [RequiredDependency {
                    source: String,
                    project_id: String,
                    required_by: [String],
                }],
                duplicate_modids: [DuplicateModId {
                    loader: String,
                    modid: String,
                    installed_filename: String,
                    existing_filenames: [String],
                }],
            }>,
        }
    }

    impl JsonOutput for DownloadReport {}
}

/// Terminal outcome for one download/install target in input order.
pub(crate) enum ItemOutcome {
    Completed(DownloadedRecord),
    Ambiguous {
        source: SourceId,
        project_name: Option<String>,
        version: String,
        candidates: Vec<ProjectFile>,
        error: error::json::Error,
    },
    Failed(error::json::Error),
}

/// One 1-based download/install target entry in input order.
pub(crate) struct ItemEntry {
    pub(crate) index: usize,
    pub(crate) input: String,
    pub(crate) outcome: ItemOutcome,
}

/// Optional post-install notices populated by `mods install` (`None` for `mods source download`).
pub(crate) struct InstallNotices<'a> {
    pub(crate) required_dependencies: &'a [RequiredDependencyNotice],
    pub(crate) duplicate_modids: &'a [DuplicateModIdNotice],
}

/// Unified non-interactive output model for `mods source download` and `mods install`.
pub(crate) struct Output<'a> {
    pub(crate) destination: &'a str,
    pub(crate) dry_run: bool,
    pub(crate) verb_past: &'a str,
    pub(crate) verb_noun: &'a str,
    pub(crate) items: &'a [ItemEntry],
    pub(crate) notices: Option<InstallNotices<'a>>,
}

impl ToJson for Output<'_> {
    type Spec = json::DownloadReport;

    fn to_json(&self) -> Self::Spec {
        use json::download_report::{
            Item, Notices, Summary,
            item::{Candidate, Status},
            notices::{DuplicateModId, RequiredDependency},
        };

        let mut succeeded = 0usize;
        let mut failed = 0usize;
        let mut ambiguous = 0usize;
        let mut items = Vec::with_capacity(self.items.len());

        for entry in self.items {
            match &entry.outcome {
                ItemOutcome::Completed(record) => {
                    succeeded += 1;
                    items.push(Item {
                        index: entry.index,
                        input: entry.input.clone(),
                        status: Status::Completed,
                        source: Some(record.source.0.clone()),
                        project_id: Some(record.reference.project.id.0.clone()),
                        project_name: record.project_name.clone(),
                        file_id: Some(record.reference.id.0.clone()),
                        name: Some(record.name.clone()),
                        version: record.version.clone(),
                        filename: Some(record.filename.clone()),
                        size: Some(record.size),
                        path: Some(record.path.to_string_lossy().into_owned()),
                        dry_run: record.dry_run || self.dry_run,
                        error: None,
                        candidates: None,
                    });
                }
                ItemOutcome::Ambiguous {
                    source,
                    project_name,
                    version,
                    candidates,
                    error,
                } => {
                    ambiguous += 1;
                    let project_id = candidates
                        .first()
                        .map(|file| file.reference.project.id.0.clone());
                    let json_candidates = candidates
                        .iter()
                        .map(|file| Candidate {
                            file_id: file.reference.id.0.clone(),
                            name: file.name.clone(),
                            filename: file.filename.clone(),
                            release_type: file.release_type.to_json(),
                            game_versions: file.game_versions.clone(),
                            loaders: file.loaders.clone(),
                            size: file.size,
                            exact_target: format!(
                                "{}:{}@file:{}",
                                source.0, file.reference.project.id.0, file.reference.id.0
                            ),
                        })
                        .collect();
                    items.push(Item {
                        index: entry.index,
                        input: entry.input.clone(),
                        status: Status::Ambiguous,
                        source: Some(source.0.clone()),
                        project_id,
                        project_name: project_name.clone(),
                        file_id: None,
                        name: None,
                        version: Some(version.clone()),
                        filename: None,
                        size: None,
                        path: None,
                        dry_run: self.dry_run,
                        error: Some(error.clone()),
                        candidates: Some(json_candidates),
                    });
                }
                ItemOutcome::Failed(error) => {
                    failed += 1;
                    items.push(Item {
                        index: entry.index,
                        input: entry.input.clone(),
                        status: Status::Failed,
                        source: None,
                        project_id: None,
                        project_name: None,
                        file_id: None,
                        name: None,
                        version: None,
                        filename: None,
                        size: None,
                        path: None,
                        dry_run: self.dry_run,
                        error: Some(error.clone()),
                        candidates: None,
                    });
                }
            }
        }

        let notices = self.notices.as_ref().map(|notices| Notices {
            required_dependencies: notices
                .required_dependencies
                .iter()
                .map(|dep| RequiredDependency {
                    source: dep.source.0.clone(),
                    project_id: dep.project_id.clone(),
                    required_by: dep.required_by.clone(),
                })
                .collect(),
            duplicate_modids: notices
                .duplicate_modids
                .iter()
                .map(|dup| DuplicateModId {
                    loader: dup.loader.clone(),
                    modid: dup.modid.clone(),
                    installed_filename: dup.installed_filename.clone(),
                    existing_filenames: dup.existing_filenames.clone(),
                })
                .collect(),
        });

        json::DownloadReport {
            destination: self.destination.to_owned(),
            dry_run: self.dry_run,
            summary: Summary {
                total: items.len(),
                succeeded,
                failed,
                ambiguous,
            },
            items,
            notices,
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let mut printed = false;
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        for entry in self.items {
            match &entry.outcome {
                ItemOutcome::Completed(record) => {
                    succeeded += 1;
                    RecordView {
                        record,
                        dry_run: self.dry_run,
                        leading_blank: printed,
                    }
                    .to_console(out, mode)?;
                    printed = true;
                }
                ItemOutcome::Ambiguous { .. } | ItemOutcome::Failed(_) => {
                    failed += 1;
                }
            }
        }
        SummaryView {
            verb_past: self.verb_past,
            verb_noun: self.verb_noun,
            dry_run: self.dry_run,
            succeeded,
            failed,
            leading_blank: printed,
        }
        .to_console(out, mode)
    }
}

/// Streaming Console view for one completed download/install record.
pub(crate) struct RecordView<'a> {
    pub(crate) record: &'a DownloadedRecord,
    pub(crate) dry_run: bool,
    pub(crate) leading_blank: bool,
}

impl ToConsole for RecordView<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut console = ConsoleWriter::new(out);
        if self.leading_blank {
            writeln!(console)?;
        }
        let record = self.record;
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
        match mode {
            ConsoleMode::Interactive => {
                writeln!(fields, "Size: {}", size(u128::from(record.size), &style))?;
            }
            ConsoleMode::Plain => {
                writeln!(fields, "Size: {} bytes", record.size)?;
            }
        }
        writeln!(
            fields,
            "Path: {}",
            style.muted(text(&record.path.to_string_lossy()))
        )
    }
}

/// Final Console summary line for `mods source download` and `mods install`.
pub(crate) struct SummaryView<'a> {
    pub(crate) verb_past: &'a str,
    pub(crate) verb_noun: &'a str,
    pub(crate) dry_run: bool,
    pub(crate) succeeded: usize,
    pub(crate) failed: usize,
    pub(crate) leading_blank: bool,
}

impl ToConsole for SummaryView<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut console = ConsoleWriter::new(out);
        if self.leading_blank {
            writeln!(console)?;
        }
        let verb_past = self.verb_past;
        let verb_noun = self.verb_noun;
        let succeeded = self.succeeded;
        let failed = self.failed;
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
        writeln!(console, "{}", line(&summary, &style))
    }
}

/// Console `stderr` presentation for post-install notices (`mods install` in Console mode).
pub(crate) struct InstallNoticesView<'a> {
    pub(crate) required_dependencies: &'a [RequiredDependencyNotice],
    pub(crate) duplicate_modids: &'a [DuplicateModIdNotice],
}

impl ToConsole for InstallNoticesView<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        if self.required_dependencies.is_empty() && self.duplicate_modids.is_empty() {
            return Ok(());
        }
        let style = match mode {
            ConsoleMode::Interactive => OutputStyle::stderr(),
            ConsoleMode::Plain => OutputStyle::plain(),
        };
        let mut console = ConsoleWriter::new(out);
        if !self.required_dependencies.is_empty() {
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
            for dep in self.required_dependencies {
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
        if !self.duplicate_modids.is_empty() {
            if !self.required_dependencies.is_empty() {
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
            for dup in self.duplicate_modids {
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
        Ok(())
    }
}
