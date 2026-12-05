//! Terminal file release summaries and escaped TSV records for remote projects.

use std::io::{self, Write};

use kacco_lib::source::{
    DependencyKind, DependencyTarget, FileDependency, FilePage, ProjectFile, ProjectRef,
    ReleaseType,
};

use super::columns::{Column, ColumnArgs};
use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text, tsv},
    },
    terminal,
};

pub(super) fn write_headers(
    output: &mut impl Write,
    columns: &[Column],
    enabled: bool,
) -> io::Result<()> {
    if enabled && !terminal::stdout_is_tty() {
        writeln!(
            output,
            "{}",
            columns
                .iter()
                .map(|column| column.name())
                .collect::<Vec<_>>()
                .join("\t")
        )?;
    }
    Ok(())
}

/// Formats file entries as Console cards/columns or unified Raw TSV matching `ColumnArgs::selected`.
pub(super) fn write_files(
    output: &mut impl Write,
    project: &ProjectRef,
    page: &FilePage,
    selected_file: Option<&ProjectFile>,
    columns: &ColumnArgs,
) -> io::Result<()> {
    let formatted = terminal::stdout_is_tty();
    let style = OutputStyle::new();
    let width = textwrap::termwidth().saturating_sub(6).max(1);
    let selected_columns = columns.selected();
    if formatted && !columns.is_explicit() {
        let mut output = ConsoleWriter::new(output);
        writeln!(
            output,
            "{} / {}",
            style.source(&project.source.0, &text(&project.source.0)),
            style.primary(text(&project.id.0))
        )?;
        let total = page
            .total
            .map(|v| v.to_string())
            .unwrap_or_else(|| "?".into());
        writeln!(
            output,
            "{}",
            style.muted(format!(
                "{} files shown · offset {} · {total} matching files",
                page.files.len(),
                page.offset
            ))
        )?;
        if page.files.is_empty() && selected_file.is_none() {
            writeln!(output, "No matching files.")?;
        }
    }
    let files = selected_file
        .into_iter()
        .map(|file| (None, file))
        .chain(super::other_files(page, selected_file).map(|(index, file)| (Some(index), file)));
    for (index, file) in files {
        let is_selected = index.is_none();
        let number = index.map(|index| page.offset + index as u64 + 1);
        let channel = channel_name(file.release_type);
        if !formatted || columns.is_explicit() {
            let values: Vec<_> = selected_columns
                .iter()
                .map(|column| cell_value(*column, project, file, number, is_selected, channel))
                .collect();
            if !formatted {
                writeln!(
                    output,
                    "{}",
                    values
                        .iter()
                        .map(|value| tsv(value))
                        .collect::<Vec<_>>()
                        .join("\t")
                )?;
            } else {
                let values: Vec<_> = selected_columns
                    .iter()
                    .zip(values)
                    .map(|(column, value)| {
                        let escaped = text(&value);
                        match column {
                            Column::Source => style.source(&value, &escaped),
                            Column::Name => style.primary(escaped),
                            Column::Version | Column::GameVersions => style.secondary(escaped),
                            Column::Loaders => file
                                .loaders
                                .iter()
                                .map(|loader| style.loader(loader, &text(loader)))
                                .collect::<Vec<_>>()
                                .join(", "),
                            _ => style.muted(escaped),
                        }
                    })
                    .collect();
                let mut console = ConsoleWriter::new(output);
                let mut output = console.subwriter();
                for line in textwrap::wrap(&values.join("  "), width) {
                    writeln!(output, "{line}")?;
                }
            }
            continue;
        }
        let mut console = ConsoleWriter::new(output);
        writeln!(console)?;
        let mut output = console.subwriter();
        let title = match number {
            Some(number) => format!("{number}. {}", text(&file.name)),
            None => format!("Selected · {}", text(&file.name)),
        };
        for line in textwrap::wrap(&title, width) {
            writeln!(output, "{}", style.primary(line))?;
        }
        let mut output = output.subwriter();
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
                writeln!(output, "{}", style.muted(line))?;
            }
        }
        if !file.dependencies.is_empty() {
            let deps = format!("Dependencies {}", format_dependencies(&file.dependencies));
            for line in textwrap::wrap(&text(&deps), width) {
                writeln!(output, "{}", style.muted(line))?;
            }
        }
        for loader in &file.loaders {
            writeln!(output, "{}", style.loader(loader, &text(loader)))?;
        }
        let download = file
            .download_url
            .as_ref()
            .map(|url| url.as_str())
            .unwrap_or("No direct download URL available");
        for line in textwrap::wrap(&text(download), width) {
            writeln!(output, "{}", style.muted(line))?;
        }
    }
    if formatted {
        writeln!(output)?;
    }
    Ok(())
}

fn channel_name(release: ReleaseType) -> &'static str {
    match release {
        ReleaseType::Release => "release",
        ReleaseType::Beta => "beta",
        ReleaseType::Alpha => "alpha",
        ReleaseType::Unknown => "unknown",
    }
}

fn cell_value(
    column: Column,
    project: &ProjectRef,
    file: &ProjectFile,
    number: Option<u64>,
    is_selected: bool,
    channel: &'static str,
) -> String {
    match column {
        Column::Index => number.map(|number| number.to_string()).unwrap_or_default(),
        Column::Selected => is_selected.to_string(),
        Column::Source => project.source.0.clone(),
        Column::Project => project.id.0.clone(),
        Column::Id => file.reference.id.0.clone(),
        Column::Name => file.name.clone(),
        Column::Version => file.version.clone().unwrap_or_default(),
        Column::Release => channel.into(),
        Column::GameVersions => file.game_versions.join(","),
        Column::Loaders => file.loaders.join(","),
        Column::Filename => file.filename.clone(),
        Column::Size => file.size.to_string(),
        Column::Dependencies => format_dependencies(&file.dependencies),
        Column::Url => file
            .download_url
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
    }
}

fn format_dependencies(dependencies: &[FileDependency]) -> String {
    dependencies
        .iter()
        .map(|dependency| {
            let kind = match dependency.kind {
                DependencyKind::Required => "required",
                DependencyKind::Optional => "optional",
                DependencyKind::Incompatible => "incompatible",
                DependencyKind::Embedded => "embedded",
                DependencyKind::Tool => "tool",
                DependencyKind::Include => "include",
            };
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
        DependencyKind, DependencyTarget, FileDependency, FileId, FileRef, ProjectFile, ProjectId,
        ProjectRef, ReleaseType, SourceId,
    };

    use super::{Column, ColumnArgs, cell_value};

    #[derive(Parser)]
    struct TestCli {
        #[command(flatten)]
        columns: ColumnArgs,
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
            hashes: Vec::new(),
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
    fn unified_columns_and_dependency_formatting_match_selected_and_regular_rows() {
        let defaults = ColumnArgs::default().selected();
        let names: Vec<_> = defaults.iter().map(|column| column.name()).collect();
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
        let pinned: Vec<_> = defaults
            .iter()
            .map(|column| cell_value(*column, &project, &file, None, true, "release"))
            .collect();
        let regular: Vec<_> = defaults
            .iter()
            .map(|column| cell_value(*column, &project, &file, Some(1), false, "release"))
            .collect();
        assert_eq!(pinned.len(), names.len());
        assert_eq!(regular.len(), names.len());
        assert_eq!(pinned[0], "");
        assert_eq!(pinned[1], "true");
        assert_eq!(regular[0], "1");
        assert_eq!(regular[1], "false");
        assert_eq!(
            pinned[12],
            "required:P7dR8mSH,optional:gvQqBUqZ@file:file-9,embedded:file:only-file,incompatible:optifine.jar"
        );

        let compact = TestCli::try_parse_from(["test", "-C", "FD"]).unwrap();
        assert_eq!(
            compact.columns.selected(),
            [Column::Id, Column::Dependencies]
        );
        let named = TestCli::try_parse_from(["test", "--columns", "dependencies,game_versions,id"])
            .unwrap();
        assert_eq!(
            named.columns.selected(),
            [Column::Id, Column::GameVersions, Column::Dependencies]
        );
        let kebab = TestCli::try_parse_from(["test", "--columns", "game-versions"]).unwrap();
        assert_eq!(kebab.columns.selected(), [Column::GameVersions]);
    }
}
