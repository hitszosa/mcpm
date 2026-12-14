//! Shared output contract for `mods source files` (`TUI`, `Console`, `TSV`, `JSON`).

use std::io::{self, Write};

use clap::ValueEnum;
use kacco_lib::source::{
    DependencyKind, DependencyTarget, FileDependency, FilePage, ProjectFile, ProjectRef,
};

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{
        ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson, ToTsv, TsvColumn,
        shared::error,
        tsv::{write_columns_header, write_columns_row},
    },
};

/// Single-project default output modes for `mods source files` (`TUI` on TTY, `TSV` on non-TTY).
pub(crate) const SINGLE_MODE: ModeSpec = ModeSpec::tui_table();

/// Single-project output modes when explicit column selection flags are passed.
pub(crate) const SINGLE_COLUMNS_MODE: ModeSpec = ModeSpec::tui_table().with_console_tty_default();

/// Multi-project output modes for `mods source files` (`Console` on TTY, `TSV` on non-TTY).
pub(crate) const MULTI_MODE: ModeSpec = ModeSpec::table();

/// Selects the effective [`ModeSpec`] for `mods source files`.
pub(crate) const fn mode(single_project: bool, explicit_columns: bool) -> ModeSpec {
    match (single_project, explicit_columns) {
        (true, false) => SINGLE_MODE,
        (true, true) => SINGLE_COLUMNS_MODE,
        (false, _) => MULTI_MODE,
    }
}

impl StableLabel for DependencyKind {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Required => "required",
            Self::Optional => "optional",
            Self::Incompatible => "incompatible",
            Self::Embedded => "embedded",
            Self::Tool => "tool",
            Self::Include => "include",
        }
    }
}

/// Selectable columns for `mods source files` Console and TSV output.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum, Debug)]
#[value(rename_all = "snake_case")]
pub(crate) enum FilesColumn {
    Index,
    Selected,
    Source,
    Project,
    Id,
    Name,
    Version,
    Release,
    #[value(alias = "game-versions")]
    GameVersions,
    Loaders,
    Filename,
    Size,
    Dependencies,
    Url,
}

impl FilesColumn {
    pub(crate) const ALL: [Self; 14] = [
        Self::Index,
        Self::Selected,
        Self::Source,
        Self::Project,
        Self::Id,
        Self::Name,
        Self::Version,
        Self::Release,
        Self::GameVersions,
        Self::Loaders,
        Self::Filename,
        Self::Size,
        Self::Dependencies,
        Self::Url,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::Selected => "selected",
            Self::Source => "source",
            Self::Project => "project",
            Self::Id => "id",
            Self::Name => "name",
            Self::Version => "version",
            Self::Release => "release",
            Self::GameVersions => "game_versions",
            Self::Loaders => "loaders",
            Self::Filename => "filename",
            Self::Size => "size",
            Self::Dependencies => "dependencies",
            Self::Url => "url",
        }
    }

    pub(crate) fn letter(self) -> char {
        match self {
            Self::Index => 'I',
            Self::Selected => 'S',
            Self::Source => 'O',
            Self::Project => 'P',
            Self::Id => 'F',
            Self::Name => 'N',
            Self::Version => 'V',
            Self::Release => 'R',
            Self::GameVersions => 'G',
            Self::Loaders => 'L',
            Self::Filename => 'A',
            Self::Size => 'B',
            Self::Dependencies => 'D',
            Self::Url => 'U',
        }
    }
}

impl TsvColumn for FilesColumn {
    const ALL: &'static [Self] = &Self::ALL;

    fn name(self) -> &'static str {
        FilesColumn::name(self)
    }
}

/// Stable JSON wire specifications for `mods source files --json`.
pub(crate) mod json {
    use crate::output::{
        json::JsonOutput,
        shared::{error, source::model},
    };

    kacco_json::json! {
        #![derive(Debug, Clone)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mods source files --json`.
        pub(crate) struct FilesReport {
            offset: u64,
            limit: u32,
            projects: [Project {
                input: String,
                source: Option<String>,
                project_id: Option<String>,
                offset: u64,
                limit: u32,
                count: usize,
                total: Option<u64>,
                error: Option<error::json::Error>,
            }],
            items: [Item {
                index: Option<u64>,
                selected: bool,
                source: String,
                project_id: String,
                file_id: String,
                name: String,
                version: Option<String>,
                release_type: model::json::ReleaseType,
                game_versions: [String],
                loaders: [String],
                filename: String,
                size: u64,
                download_url: Option<String>,
                hashes: [model::json::FileHash],
                dependencies: [Dependency {
                    kind: #[serde(rename_all = "snake_case")] enum {
                        Required,
                        Optional,
                        Incompatible,
                        Embedded,
                        Tool,
                        Include,
                    },
                    target_type: #[serde(rename_all = "snake_case")] enum {
                        Project,
                        File,
                        Filename,
                    },
                    source: Option<String>,
                    project_id: Option<String>,
                    file_id: Option<String>,
                    filename: Option<String>,
                }],
            }],
        }
    }

    impl JsonOutput for FilesReport {}
}

/// Borrowed view of one resolved project's files for streaming Console and TSV presentation.
pub(crate) struct ProjectView<'a> {
    pub(crate) project: &'a ProjectRef,
    pub(crate) page: &'a FilePage,
    pub(crate) selected_file: Option<&'a ProjectFile>,
    pub(crate) console_columns: &'a [FilesColumn],
    pub(crate) explicit_columns: bool,
}

impl ProjectView<'_> {
    /// Streams escaped TSV rows for this project without emitting headers.
    pub(crate) fn write_tsv_rows(
        &self,
        out: &mut impl Write,
        columns: &[FilesColumn],
    ) -> io::Result<()> {
        for (index, file) in iter_files(self.page, self.selected_file) {
            let is_selected = index.is_none();
            let number = index.map(|idx| self.page.offset + idx as u64 + 1);
            let channel = file.release_type.stable_label();
            write_columns_row(out, columns, |column| {
                cell_value(column, self.project, file, number, is_selected, channel)
            })?;
        }
        Ok(())
    }
}

impl ToConsole for ProjectView<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Interactive => write_project_interactive(
                out,
                self.project,
                self.page,
                self.selected_file,
                self.console_columns,
                self.explicit_columns,
            ),
            ConsoleMode::Plain => write_project_plain(
                out,
                self.project,
                self.page,
                self.selected_file,
                self.console_columns,
                self.explicit_columns,
            ),
        }
    }
}

/// Outcome of resolving one requested project target for `mods source files`.
pub(crate) enum ProjectOutcome {
    Ok {
        project: ProjectRef,
        page: FilePage,
        selected: Option<ProjectFile>,
    },
    Err {
        source: Option<String>,
        error: error::json::Error,
    },
}

/// One requested project target and its resolution outcome.
pub(crate) struct ProjectEntry {
    pub(crate) input: String,
    pub(crate) outcome: ProjectOutcome,
}

/// Unified non-interactive output model for `mods source files` (`Console`, `TSV`, `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) offset: u64,
    pub(crate) limit: u32,
    pub(crate) projects: Vec<ProjectEntry>,
    pub(crate) console_columns: &'a [FilesColumn],
    pub(crate) explicit_columns: bool,
}

impl ToJson for Output<'_> {
    type Spec = json::FilesReport;

    fn to_json(&self) -> Self::Spec {
        use json::files_report::{
            Item, Project,
            item::{
                Dependency,
                dependency::{Kind, TargetType},
            },
        };

        let mut projects = Vec::with_capacity(self.projects.len());
        let mut items = Vec::new();
        for entry in &self.projects {
            match &entry.outcome {
                ProjectOutcome::Ok {
                    project,
                    page,
                    selected,
                } => {
                    projects.push(Project {
                        input: entry.input.clone(),
                        source: Some(project.source.0.clone()),
                        project_id: Some(project.id.0.clone()),
                        offset: page.offset,
                        limit: self.limit,
                        count: page.files.len(),
                        total: page.total,
                        error: None,
                    });
                    for (index, file) in iter_files(page, selected.as_ref()) {
                        let is_selected = index.is_none();
                        let number = index.map(|idx| page.offset + idx as u64 + 1);
                        let release_type = file.release_type.to_json();
                        let dependencies = file
                            .dependencies
                            .iter()
                            .map(|dep| {
                                let kind = match dep.kind {
                                    DependencyKind::Required => Kind::Required,
                                    DependencyKind::Optional => Kind::Optional,
                                    DependencyKind::Incompatible => Kind::Incompatible,
                                    DependencyKind::Embedded => Kind::Embedded,
                                    DependencyKind::Tool => Kind::Tool,
                                    DependencyKind::Include => Kind::Include,
                                };
                                match &dep.target {
                                    DependencyTarget::Project(proj) => Dependency {
                                        kind,
                                        target_type: TargetType::Project,
                                        source: Some(proj.source.0.clone()),
                                        project_id: Some(proj.id.0.clone()),
                                        file_id: None,
                                        filename: None,
                                    },
                                    DependencyTarget::File(f) => Dependency {
                                        kind,
                                        target_type: TargetType::File,
                                        source: Some(f.project.source.0.clone()),
                                        project_id: (!f.project.id.0.is_empty())
                                            .then(|| f.project.id.0.clone()),
                                        file_id: Some(f.id.0.clone()),
                                        filename: None,
                                    },
                                    DependencyTarget::Filename(name) => Dependency {
                                        kind,
                                        target_type: TargetType::Filename,
                                        source: None,
                                        project_id: None,
                                        file_id: None,
                                        filename: Some(name.clone()),
                                    },
                                }
                            })
                            .collect();
                        items.push(Item {
                            index: number,
                            selected: is_selected,
                            source: project.source.0.clone(),
                            project_id: project.id.0.clone(),
                            file_id: file.reference.id.0.clone(),
                            name: file.name.clone(),
                            version: file.version.clone(),
                            release_type,
                            game_versions: file.game_versions.clone(),
                            loaders: file.loaders.clone(),
                            filename: file.filename.clone(),
                            size: file.size,
                            download_url: file.download_url.as_ref().map(ToString::to_string),
                            hashes: file.hashes.iter().map(ToJson::to_json).collect(),
                            dependencies,
                        });
                    }
                }
                ProjectOutcome::Err { source, error } => {
                    projects.push(Project {
                        input: entry.input.clone(),
                        source: source.clone(),
                        project_id: None,
                        offset: self.offset,
                        limit: self.limit,
                        count: 0,
                        total: None,
                        error: Some(error.clone()),
                    });
                }
            }
        }

        json::FilesReport {
            offset: self.offset,
            limit: self.limit,
            projects,
            items,
        }
    }
}

impl ToTsv for Output<'_> {
    type Column = FilesColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        let any_ok = self
            .projects
            .iter()
            .any(|entry| matches!(entry.outcome, ProjectOutcome::Ok { .. }));
        if any_ok {
            write_columns_header(out, headers, columns)?;
        }
        for entry in &self.projects {
            let ProjectOutcome::Ok {
                project,
                page,
                selected,
            } = &entry.outcome
            else {
                continue;
            };
            ProjectView {
                project,
                page,
                selected_file: selected.as_ref(),
                console_columns: self.console_columns,
                explicit_columns: self.explicit_columns,
            }
            .write_tsv_rows(out, columns)?;
        }
        Ok(())
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        for entry in &self.projects {
            let ProjectOutcome::Ok {
                project,
                page,
                selected,
            } = &entry.outcome
            else {
                continue;
            };
            ProjectView {
                project,
                page,
                selected_file: selected.as_ref(),
                console_columns: self.console_columns,
                explicit_columns: self.explicit_columns,
            }
            .to_console(out, mode)?;
        }
        Ok(())
    }
}

fn write_project_interactive(
    out: &mut impl Write,
    project: &ProjectRef,
    page: &FilePage,
    selected_file: Option<&ProjectFile>,
    selected_columns: &[FilesColumn],
    explicit_columns: bool,
) -> io::Result<()> {
    let style = OutputStyle::new();
    let width = textwrap::termwidth().saturating_sub(6).max(1);
    if !explicit_columns {
        let mut console = ConsoleWriter::new(out);
        writeln!(
            console,
            "{} / {}",
            style.source(&project.source.0, &text(&project.source.0)),
            style.primary(text(&project.id.0))
        )?;
        let total = page
            .total
            .map(|v| v.to_string())
            .unwrap_or_else(|| "?".into());
        writeln!(
            console,
            "{}",
            style.muted(format!(
                "{} files shown · offset {} · {total} matching files",
                page.files.len(),
                page.offset
            ))
        )?;
        if page.files.is_empty() && selected_file.is_none() {
            writeln!(console, "No matching files.")?;
        }
    }
    for (index, file) in iter_files(page, selected_file) {
        let is_selected = index.is_none();
        let number = index.map(|idx| page.offset + idx as u64 + 1);
        let channel = file.release_type.stable_label();
        if explicit_columns {
            let values: Vec<_> = selected_columns
                .iter()
                .map(|column| {
                    let value = cell_value(*column, project, file, number, is_selected, channel);
                    let escaped = text(&value);
                    match column {
                        FilesColumn::Source => style.source(&value, &escaped),
                        FilesColumn::Name => style.primary(escaped),
                        FilesColumn::Version | FilesColumn::GameVersions => {
                            style.secondary(escaped)
                        }
                        FilesColumn::Loaders => file
                            .loaders
                            .iter()
                            .map(|loader| style.loader(loader, &text(loader)))
                            .collect::<Vec<_>>()
                            .join(", "),
                        _ => style.muted(escaped),
                    }
                })
                .collect();
            let mut console = ConsoleWriter::new(out);
            let mut sub = console.subwriter();
            for line in textwrap::wrap(&values.join("  "), width) {
                writeln!(sub, "{line}")?;
            }
            continue;
        }
        let mut console = ConsoleWriter::new(out);
        writeln!(console)?;
        let mut sub = console.subwriter();
        let title = match number {
            Some(number) => format!("{number}. {}", text(&file.name)),
            None => format!("Selected · {}", text(&file.name)),
        };
        for line in textwrap::wrap(&title, width) {
            writeln!(sub, "{}", style.primary(line))?;
        }
        let mut body = sub.subwriter();
        let version = file.version.as_deref().unwrap_or("unknown");
        for value in [
            format!("ID {} · Version {version} · {channel}", file.reference.id.0),
            format!("Minecraft {}", file.game_versions.join(", ")),
            format!(
                "{} · {} bytes · {} dependencies",
                file.filename,
                file.size,
                file.dependencies.len()
            ),
        ] {
            for line in textwrap::wrap(&text(&value), width) {
                writeln!(body, "{}", style.muted(line))?;
            }
        }
        if !file.dependencies.is_empty() {
            let deps = format!("Dependencies {}", format_dependencies(&file.dependencies));
            for line in textwrap::wrap(&text(&deps), width) {
                writeln!(body, "{}", style.muted(line))?;
            }
        }
        for loader in &file.loaders {
            writeln!(body, "{}", style.loader(loader, &text(loader)))?;
        }
        let download = file
            .download_url
            .as_ref()
            .map(|url| url.as_str())
            .unwrap_or("No direct download URL available");
        for line in textwrap::wrap(&text(download), width) {
            writeln!(body, "{}", style.muted(line))?;
        }
    }
    writeln!(out)?;
    Ok(())
}

fn write_project_plain(
    out: &mut impl Write,
    project: &ProjectRef,
    page: &FilePage,
    selected_file: Option<&ProjectFile>,
    selected_columns: &[FilesColumn],
    explicit_columns: bool,
) -> io::Result<()> {
    if !explicit_columns {
        writeln!(out, "{} / {}", text(&project.source.0), text(&project.id.0))?;
        let total = page
            .total
            .map(|v| v.to_string())
            .unwrap_or_else(|| "?".into());
        writeln!(
            out,
            "{} files shown · offset {} · {total} matching files",
            page.files.len(),
            page.offset
        )?;
        if page.files.is_empty() && selected_file.is_none() {
            writeln!(out, "No matching files.")?;
        }
    }
    for (index, file) in iter_files(page, selected_file) {
        let is_selected = index.is_none();
        let number = index.map(|idx| page.offset + idx as u64 + 1);
        let channel = file.release_type.stable_label();
        if explicit_columns {
            let values: Vec<_> = selected_columns
                .iter()
                .map(|column| text(&cell_value(*column, project, file, number, is_selected, channel)))
                .collect();
            writeln!(out, "{}", values.join("  "))?;
            continue;
        }
        writeln!(out)?;
        match number {
            Some(number) => writeln!(out, "{number}. {}", text(&file.name))?,
            None => writeln!(out, "Selected · {}", text(&file.name))?,
        }
        let version = file.version.as_deref().unwrap_or("unknown");
        writeln!(
            out,
            "  ID: {} · Version: {} · {channel}",
            text(&file.reference.id.0),
            text(version)
        )?;
        writeln!(out, "  Minecraft: {}", text(&file.game_versions.join(", ")))?;
        if !file.loaders.is_empty() {
            writeln!(out, "  Loaders: {}", text(&file.loaders.join(", ")))?;
        }
        writeln!(
            out,
            "  File: {} ({} bytes, {} dependencies)",
            text(&file.filename),
            file.size,
            file.dependencies.len()
        )?;
        if !file.dependencies.is_empty() {
            writeln!(
                out,
                "  Dependencies: {}",
                text(&format_dependencies(&file.dependencies))
            )?;
        }
        let download = file
            .download_url
            .as_ref()
            .map(|url| url.as_str())
            .unwrap_or("No direct download URL available");
        writeln!(out, "  URL: {}", text(download))?;
    }
    writeln!(out)?;
    Ok(())
}

/// Keeps provider pagination and numbering intact while placing the pinned file first.
fn iter_files<'a>(
    page: &'a FilePage,
    selected: Option<&'a ProjectFile>,
) -> impl Iterator<Item = (Option<usize>, &'a ProjectFile)> {
    selected.into_iter().map(|file| (None, file)).chain(
        page.files
            .iter()
            .enumerate()
            .filter(move |(_, file)| {
                selected.is_none_or(|selected| file.reference != selected.reference)
            })
            .map(|(index, file)| (Some(index), file)),
    )
}

pub(crate) fn cell_value(
    column: FilesColumn,
    project: &ProjectRef,
    file: &ProjectFile,
    number: Option<u64>,
    is_selected: bool,
    channel: &'static str,
) -> String {
    match column {
        FilesColumn::Index => number.map(|number| number.to_string()).unwrap_or_default(),
        FilesColumn::Selected => is_selected.to_string(),
        FilesColumn::Source => project.source.0.clone(),
        FilesColumn::Project => project.id.0.clone(),
        FilesColumn::Id => file.reference.id.0.clone(),
        FilesColumn::Name => file.name.clone(),
        FilesColumn::Version => file.version.clone().unwrap_or_default(),
        FilesColumn::Release => channel.into(),
        FilesColumn::GameVersions => file.game_versions.join(","),
        FilesColumn::Loaders => file.loaders.join(","),
        FilesColumn::Filename => file.filename.clone(),
        FilesColumn::Size => file.size.to_string(),
        FilesColumn::Dependencies => format_dependencies(&file.dependencies),
        FilesColumn::Url => file
            .download_url
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
    }
}

pub(crate) fn format_dependencies(dependencies: &[FileDependency]) -> String {
    dependencies
        .iter()
        .map(|dependency| {
            let kind = dependency.kind.stable_label();
            let target = match &dependency.target {
                DependencyTarget::Project(project) => project.id.0.clone(),
                DependencyTarget::File(file) => {
                    if file.project.id.0.is_empty() {
                        format!("file:{}", file.id.0)
                    } else {
                        format!("{}@file:{}", file.project.id.0, file.id.0)
                    }
                }
                DependencyTarget::Filename(name) => name.clone(),
            };
            format!("{kind}:{target}")
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use kacco_lib::source::{
        DependencyKind, DependencyTarget, FileDependency, FileHash, FileId, FilePage, FileRef,
        ProjectFile, ProjectId, ProjectRef, ReleaseType, SourceId,
    };

    use super::{FilesColumn, Output, ProjectEntry, ProjectOutcome, cell_value};
    use crate::output::{ConsoleMode, ToConsole, ToJson};

    #[derive(Parser)]
    struct TestCli {
        #[arg(long, value_enum, value_delimiter = ',')]
        columns: Vec<FilesColumn>,
    }

    fn sample_file() -> (ProjectRef, ProjectFile) {
        let project = ProjectRef {
            source: SourceId("modrinth".into()),
            id: ProjectId("AANobbMI".into()),
        };
        let file = ProjectFile {
            reference: FileRef {
                project: project.clone(),
                id: FileId("yaoBL9D9".into()),
            },
            name: "Sodium 0.6.0".into(),
            version: Some("mc1.21.1-0.6.0-fabric".into()),
            filename: "sodium-fabric-0.6.0+mc1.21.1.jar".into(),
            size: 123_456,
            release_type: ReleaseType::Release,
            game_versions: vec!["1.21.1".into()],
            loaders: vec!["fabric".into()],
            download_url: Some("https://cdn.modrinth.com/sodium.jar".parse().unwrap()),
            hashes: vec![FileHash::Sha1(
                "a9993e364706816aba3e25717850c26c9cd0d89d".into(),
            )],
            dependencies: vec![
                FileDependency {
                    kind: DependencyKind::Required,
                    target: DependencyTarget::Project(ProjectRef {
                        source: SourceId("modrinth".into()),
                        id: ProjectId("P7dR8mSH".into()),
                    }),
                },
                FileDependency {
                    kind: DependencyKind::Optional,
                    target: DependencyTarget::File(FileRef {
                        project: ProjectRef {
                            source: SourceId("modrinth".into()),
                            id: ProjectId("gvQqBUqZ".into()),
                        },
                        id: FileId("file-9".into()),
                    }),
                },
                FileDependency {
                    kind: DependencyKind::Embedded,
                    target: DependencyTarget::File(FileRef {
                        project: ProjectRef {
                            source: SourceId("modrinth".into()),
                            id: ProjectId(String::new()),
                        },
                        id: FileId("only-file".into()),
                    }),
                },
                FileDependency {
                    kind: DependencyKind::Incompatible,
                    target: DependencyTarget::Filename("optifine.jar".into()),
                },
            ],
        };
        (project, file)
    }

    #[test]
    fn unified_columns_json_and_plain_console_match_spec() {
        let names: Vec<_> = FilesColumn::ALL.iter().map(|col| col.name()).collect();
        assert_eq!(
            names,
            [
                "index",
                "selected",
                "source",
                "project",
                "id",
                "name",
                "version",
                "release",
                "game_versions",
                "loaders",
                "filename",
                "size",
                "dependencies",
                "url",
            ]
        );

        let (project, file) = sample_file();
        let pinned: Vec<_> = FilesColumn::ALL
            .iter()
            .map(|column| cell_value(*column, &project, &file, None, true, "release"))
            .collect();
        let regular: Vec<_> = FilesColumn::ALL
            .iter()
            .map(|column| cell_value(*column, &project, &file, Some(1), false, "release"))
            .collect();
        assert_eq!(pinned[0], "");
        assert_eq!(pinned[1], "true");
        assert_eq!(regular[0], "1");
        assert_eq!(regular[1], "false");
        assert_eq!(
            pinned[12],
            "required:P7dR8mSH,optional:gvQqBUqZ@file:file-9,embedded:file:only-file,incompatible:optifine.jar"
        );

        let snake = TestCli::try_parse_from(["test", "--columns", "game_versions"]).unwrap();
        assert_eq!(snake.columns, [FilesColumn::GameVersions]);
        let kebab = TestCli::try_parse_from(["test", "--columns", "game-versions"]).unwrap();
        assert_eq!(kebab.columns, [FilesColumn::GameVersions]);

        let report = Output {
            offset: 0,
            limit: 20,
            projects: vec![ProjectEntry {
                input: "sodium".into(),
                outcome: ProjectOutcome::Ok {
                    project,
                    page: FilePage {
                        files: vec![file.clone()],
                        offset: 0,
                        total: Some(85),
                    },
                    selected: Some(file),
                },
            }],
            console_columns: FilesColumn::ALL.as_slice(),
            explicit_columns: false,
        };

        let line = serde_json::to_string(&report.to_json()).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(parsed["projects"][0]["limit"], 20);
        assert_eq!(parsed["projects"][0]["count"], 1);
        assert_eq!(parsed["items"][0]["project_id"], "AANobbMI");
        assert_eq!(parsed["items"][0]["file_id"], "yaoBL9D9");
        assert_eq!(parsed["items"][0]["release_type"], "release");
        assert_eq!(
            parsed["items"][0]["download_url"],
            "https://cdn.modrinth.com/sodium.jar"
        );
        assert_eq!(parsed["items"][0]["hashes"][0]["algorithm"], "sha1");
        assert_eq!(parsed["items"][0]["dependencies"][0]["source"], "modrinth");
        assert_eq!(
            parsed["items"][0]["dependencies"][3]["source"],
            serde_json::Value::Null
        );

        let mut plain = Vec::new();
        report.to_console(&mut plain, ConsoleMode::Plain).unwrap();
        let plain = String::from_utf8(plain).unwrap();
        assert!(!plain.contains("\x1b["));
        assert!(plain.contains("URL: https://cdn.modrinth.com/sodium.jar"));
        assert!(plain.contains("Selected · Sodium 0.6.0"));
    }
}
