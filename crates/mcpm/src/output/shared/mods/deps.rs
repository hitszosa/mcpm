//! Shared output contract (`Console`, `TSV`, `JSON`) for standalone and server-scoped `mods deps`.

use std::{
    io::{self, Write},
    path::Path,
};

use clap::ValueEnum;
use kacco::operations::mods::loading::inspection::File;

use crate::{
    display::{console::ConsoleWriter, style::text},
    output::{
        ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson, ToTsv, TsvColumn,
        tsv::{write_columns_header, write_columns_row},
    },
};

use super::meta::{format_dependency, format_version};

/// Supported output modes for `mods deps` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Selectable TSV columns for `mods deps` (11 total; first 9 included by default).
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum DepsColumn {
    Path,
    Source,
    Loader,
    Modid,
    Version,
    DepKind,
    DepModid,
    VersionReq,
    Side,
    Ordering,
    Reason,
}

impl DepsColumn {
    /// Default 9 TSV columns (`ordering` and `reason` are optional opt-in columns).
    pub(crate) const DEFAULTS: &'static [Self] = &[
        Self::Path,
        Self::Source,
        Self::Loader,
        Self::Modid,
        Self::Version,
        Self::DepKind,
        Self::DepModid,
        Self::VersionReq,
        Self::Side,
    ];
}

impl TsvColumn for DepsColumn {
    const ALL: &'static [Self] = &[
        Self::Path,
        Self::Source,
        Self::Loader,
        Self::Modid,
        Self::Version,
        Self::DepKind,
        Self::DepModid,
        Self::VersionReq,
        Self::Side,
        Self::Ordering,
        Self::Reason,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Path => "path",
            Self::Source => "source",
            Self::Loader => "loader",
            Self::Modid => "modid",
            Self::Version => "version",
            Self::DepKind => "dep_kind",
            Self::DepModid => "dep_modid",
            Self::VersionReq => "version_req",
            Self::Side => "side",
            Self::Ordering => "ordering",
            Self::Reason => "reason",
        }
    }
}

/// Stable JSON wire specifications for `mods deps --json`.
pub(crate) mod json {
    use crate::output::{
        json::JsonOutput,
        shared::mods::meta::json::{
            DependencyKind, DependencyOrdering, DependencySide, VersionConstraint,
        },
    };

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level element of `mods deps --json` array.
        pub(crate) struct DepItem {
            path: String,
            filename: String,
            source: [String],
            loader: String,
            modid: String,
            name: String,
            version: String,
            dep_kind: DependencyKind,
            dep_modid: String,
            version_requirement: VersionConstraint,
            side: Option<DependencySide>,
            ordering: Option<DependencyOrdering>,
            reason: Option<String>,
        }
    }

    impl JsonOutput for DepItem {}
}

/// Streaming Console model for one inspected file in `mods deps`.
pub(crate) struct FileConsole<'a, F> {
    pub(crate) file: &'a File,
    pub(crate) source_parts: F,
}

impl<F> ToConsole for FileConsole<'_, F>
where
    F: Fn(&Path, &[String], &str) -> Vec<String>,
{
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut out = ConsoleWriter::new(out);
        let outer_path = text(&self.file.path);
        writeln!(out, "{}", style.muted(format!("File: {outer_path}")))?;
        if !self.file.failed_loaders.is_empty() {
            writeln!(
                out,
                "{}",
                style.warning(format!(
                    "Identification: incomplete (failed loaders: {})",
                    self.file
                        .failed_loaders
                        .iter()
                        .map(|loader| text(loader))
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            )?;
        }
        let outer = Path::new(&self.file.path);
        for metadata in &self.file.metadata {
            writeln!(
                out,
                "\n{}{}",
                style.muted("Loader: "),
                style.loader(&metadata.loader, &text(&metadata.loader_name))
            )?;
            let mut out = out.subwriter();
            for (index, record) in metadata.records.iter().enumerate() {
                if index > 0 {
                    writeln!(out)?;
                }
                let info = &record.info;
                writeln!(
                    out,
                    "{}{} ({}) {}",
                    style.muted("Mod: "),
                    style.primary(text(&info.name)),
                    style.important(text(&info.modid)),
                    style.secondary(text(&info.version))
                )?;
                let source = (self.source_parts)(outer, &record.source, &self.file.filename)
                    .into_iter()
                    .map(|part| style.muted(text(&part)))
                    .collect::<Vec<_>>()
                    .join(&style.important("!"));
                writeln!(out, "{}{source}", style.muted("Source: "))?;
                if info.dependencies.is_empty() {
                    writeln!(out, "{}", style.muted("Dependencies: none declared"))?;
                } else {
                    writeln!(out, "{}", style.important("Dependencies:"))?;
                    let mut out = out.subwriter();
                    for dependency in &info.dependencies {
                        writeln!(out, "{}", format_dependency(dependency, &style))?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// Unified batch output model for `mods deps` (`Console`, `TSV`, `JSON`).
#[allow(dead_code)] // Re-exported in leaf mirrors and exercised by unit tests; streaming commands use FileConsole/write_tsv_file/write_json
pub(crate) struct Output<'a, F = fn(&Path, &[String], &str) -> Vec<String>> {
    pub(crate) files: &'a [File],
    pub(crate) source_parts: F,
}

impl<F> ToConsole for Output<'_, F>
where
    F: Fn(&Path, &[String], &str) -> Vec<String>,
{
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        for (index, file) in self.files.iter().enumerate() {
            if index > 0 {
                writeln!(out)?;
            }
            FileConsole {
                file,
                source_parts: &self.source_parts,
            }
            .to_console(out, mode)?;
        }
        Ok(())
    }
}

impl<F> ToTsv for Output<'_, F>
where
    F: Fn(&Path, &[String], &str) -> Vec<String>,
{
    type Column = DepsColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        write_tsv_header(out, headers, columns)?;
        for file in self.files {
            write_tsv_file(out, file, &self.source_parts, columns)?;
        }
        Ok(())
    }
}

/// JSON-only projection over inspected files (structurally excludes `--path-style`).
pub(crate) struct JsonFiles<'a>(pub(crate) &'a [File]);

impl ToJson for JsonFiles<'_> {
    type Spec = Vec<json::DepItem>;

    fn to_json(&self) -> Self::Spec {
        let mut rows = Vec::new();
        for file in self.0 {
            for metadata in &file.metadata {
                for record in &metadata.records {
                    for dependency in &record.info.dependencies {
                        rows.push(json::DepItem {
                            path: file.path.clone(),
                            filename: file.filename.clone(),
                            source: record.source.clone(),
                            loader: metadata.loader.clone(),
                            modid: record.info.modid.clone(),
                            name: record.info.name.clone(),
                            version: record.info.version.clone(),
                            dep_kind: dependency.kind.to_json(),
                            dep_modid: dependency.id.clone(),
                            version_requirement: dependency.version_requirement.to_json(),
                            side: dependency.side.as_ref().map(ToJson::to_json),
                            ordering: dependency.ordering.as_ref().map(ToJson::to_json),
                            reason: dependency.reason.clone(),
                        });
                    }
                }
            }
        }
        rows
    }
}

impl<F> ToJson for Output<'_, F> {
    type Spec = Vec<json::DepItem>;

    fn to_json(&self) -> Self::Spec {
        JsonFiles(self.files).to_json()
    }
}

/// Writes the TSV header row for `mods deps` when `-H`/`--headers` is enabled.
pub(crate) fn write_tsv_header(
    out: &mut impl Write,
    enabled: bool,
    columns: &[DepsColumn],
) -> io::Result<()> {
    write_columns_header(out, enabled, columns)
}

/// Streams one inspected file's dependency rows as escaped TSV.
pub(crate) fn write_tsv_file(
    out: &mut impl Write,
    file: &File,
    source_parts: impl Fn(&Path, &[String], &str) -> Vec<String>,
    columns: &[DepsColumn],
) -> io::Result<()> {
    let outer = Path::new(&file.path);
    for metadata in &file.metadata {
        for record in &metadata.records {
            if record.info.dependencies.is_empty() {
                continue;
            }
            let source = source_parts(outer, &record.source, &file.filename).join("!");
            for dependency in &record.info.dependencies {
                let kind = dependency.kind.stable_label();
                let version_req = format_version(&dependency.version_requirement);
                let side = dependency
                    .side
                    .as_ref()
                    .map(StableLabel::stable_label)
                    .unwrap_or("");
                let ordering = dependency
                    .ordering
                    .as_ref()
                    .map(StableLabel::stable_label)
                    .unwrap_or("");
                let reason = dependency.reason.as_deref().unwrap_or("");
                write_columns_row(out, columns, |column| match column {
                    DepsColumn::Path => file.path.as_str(),
                    DepsColumn::Source => source.as_str(),
                    DepsColumn::Loader => metadata.loader.as_str(),
                    DepsColumn::Modid => record.info.modid.as_str(),
                    DepsColumn::Version => record.info.version.as_str(),
                    DepsColumn::DepKind => kind,
                    DepsColumn::DepModid => dependency.id.as_str(),
                    DepsColumn::VersionReq => version_req.as_str(),
                    DepsColumn::Side => side,
                    DepsColumn::Ordering => ordering,
                    DepsColumn::Reason => reason,
                })?;
            }
        }
    }
    Ok(())
}

/// Writes the compact JSON array for `mods deps --json` via the single JSON gateway.
pub(crate) fn write_json(out: &mut impl Write, files: &[File]) -> io::Result<()> {
    crate::output::json::write_value(out, &JsonFiles(files))
}

#[cfg(test)]
mod tests {
    use kacco::operations::mods::loading::inspection::{Declaration, Metadata};
    use kacco_lib::local::mcmod::{
        ModInfo, VersionConstraint, VersionOperator,
        dependency::{Dependency, DependencyKind, DependencyOrdering, DependencySide},
    };

    use super::*;

    fn sample_file() -> File {
        File {
            path: "mods\\pack.jar".into(),
            filename: "pack.jar".into(),
            enabled: true,
            metadata: vec![Metadata {
                loader: "fabric".into(),
                loader_name: "Fabric".into(),
                records: vec![
                    Declaration {
                        info: ModInfo {
                            name: "No Deps".into(),
                            modid: "empty_mod".into(),
                            version: "0.1.0".into(),
                            dependencies: Vec::new(),
                        },
                        source: Vec::new(),
                    },
                    Declaration {
                        info: ModInfo {
                            name: "With Deps".into(),
                            modid: "dep_mod".into(),
                            version: "2.0\tdev".into(),
                            dependencies: vec![
                                Dependency {
                                    id: "fabric-api".into(),
                                    kind: DependencyKind::Required,
                                    version_requirement: VersionConstraint::Compare {
                                        operator: VersionOperator::GreaterOrEqual,
                                        version: "0.100.0".into(),
                                    },
                                    side: Some(DependencySide::Client),
                                    ordering: Some(DependencyOrdering::AfterTarget),
                                    reason: Some("optional\tclient".into()),
                                },
                                Dependency {
                                    id: "legacy".into(),
                                    kind: DependencyKind::Breaks,
                                    version_requirement: VersionConstraint::Any,
                                    side: None,
                                    ordering: None,
                                    reason: None,
                                },
                            ],
                        },
                        source: vec!["META-INF/jars/child.jar".into()],
                    },
                ],
            }],
            failed_loaders: Vec::new(),
        }
    }

    fn full_parts(outer: &Path, nested: &[String], _filename: &str) -> Vec<String> {
        std::iter::once(outer.display().to_string())
            .chain(nested.iter().cloned())
            .collect()
    }

    fn inner_parts(_outer: &Path, nested: &[String], filename: &str) -> Vec<String> {
        vec![
            nested
                .last()
                .map(|member| member.rsplit('/').next().unwrap_or(member).to_owned())
                .unwrap_or_else(|| filename.to_owned()),
        ]
    }

    #[test]
    fn deps_tsv_default_9_optional_11_and_json_13_fields_match_contract() {
        let file = sample_file();

        // Default 9 columns
        let mut out = Vec::new();
        write_tsv_header(&mut out, true, DepsColumn::DEFAULTS).unwrap();
        write_tsv_file(&mut out, &file, full_parts, DepsColumn::DEFAULTS).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            concat!(
                "path\tsource\tloader\tmodid\tversion\tdep_kind\tdep_modid\tversion_req\tside\n",
                "mods\\\\pack.jar\tmods\\\\pack.jar!META-INF/jars/child.jar\tfabric\tdep_mod\t2.0\\tdev\trequired\tfabric-api\t>=0.100.0\tclient\n",
                "mods\\\\pack.jar\tmods\\\\pack.jar!META-INF/jars/child.jar\tfabric\tdep_mod\t2.0\\tdev\tbreaks\tlegacy\t*\t\n",
            )
        );

        // Optional columns ordering & reason
        let mut extra = Vec::new();
        let cols = [
            DepsColumn::Modid,
            DepsColumn::DepKind,
            DepsColumn::DepModid,
            DepsColumn::Ordering,
            DepsColumn::Reason,
        ];
        write_tsv_header(&mut extra, true, &cols).unwrap();
        write_tsv_file(&mut extra, &file, inner_parts, &cols).unwrap();
        assert_eq!(
            String::from_utf8(extra).unwrap(),
            concat!(
                "modid\tdep_kind\tdep_modid\tordering\treason\n",
                "dep_mod\trequired\tfabric-api\tafter_target\toptional\\tclient\n",
                "dep_mod\tbreaks\tlegacy\t\t\n",
            )
        );

        // JSON 13 fields with structured version_requirement AST and array source
        let mut json_out = Vec::new();
        write_json(&mut json_out, std::slice::from_ref(&file)).unwrap();
        let rows: serde_json::Value = serde_json::from_slice(&json_out).unwrap();
        let arr = rows.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["path"], "mods\\pack.jar");
        assert_eq!(arr[0]["filename"], "pack.jar");
        assert_eq!(
            arr[0]["source"],
            serde_json::json!(["META-INF/jars/child.jar"])
        );
        assert_eq!(arr[0]["name"], "With Deps");
        assert_eq!(arr[0]["dep_kind"], "required");
        assert_eq!(
            arr[0]["version_requirement"],
            serde_json::json!({
                "type": "compare",
                "value": { "operator": "greater_or_equal", "version": "0.100.0" }
            })
        );
        assert_eq!(arr[0]["side"], "client");
        assert_eq!(arr[0]["ordering"], "after_target");
        assert_eq!(arr[0]["reason"], "optional\tclient");
        assert_eq!(arr[1]["version_requirement"], serde_json::json!({ "type": "any" }));
        assert!(arr[1]["side"].is_null());
        assert!(arr[1]["ordering"].is_null());
        assert!(arr[1]["reason"].is_null());

        // Plain console output has zero ANSI escapes
        let mut plain = Vec::new();
        FileConsole {
            file: &file,
            source_parts: full_parts,
        }
        .to_console(&mut plain, ConsoleMode::Plain)
        .unwrap();
        let plain_str = String::from_utf8(plain).unwrap();
        assert!(!plain_str.contains("\x1b["));
        assert!(plain_str.contains("Dependencies: none declared"));
        assert!(plain_str.contains("ordering=after target"));
    }
}
