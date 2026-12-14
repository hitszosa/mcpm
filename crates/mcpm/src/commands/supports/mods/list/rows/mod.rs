//! Shared semantic mod rows used by interactive and line-oriented renderers.

use std::{collections::HashSet, ops::Range};

use kacco::operations::mods::loading::mod_records;
use kacco_lib::local::{
    mcmod::{ModEntry, ModStatus},
    modloader::ModLoaderKind,
};
use kacco_rich::Role;

use crate::{
    display::styled::{StyledSegment, Tone},
    output::shared::mods::list::{ListRow, ListRowRecord},
};

use super::{ListedFile, super::source_path::PathArgs, columns::Column};

mod index;
pub(super) use index::{IndexType, align};

/// Semantic paint reuses the shared `display::styled::Tone` primitive across TUI and Console.
pub(super) type Paint = Tone;

#[derive(Clone, Debug)]
pub(super) struct Piece {
    pub(super) text: String,
    pub(super) style: Paint,
    /// Semantic value within a decorated fragment, such as a loader name.
    pub(super) value: Option<Range<usize>>,
}

impl Piece {
    pub(super) fn new(value: impl AsRef<str>, style: Paint) -> Self {
        Self {
            text: crate::display::style::text(value.as_ref()),
            style,
            value: None,
        }
    }
}

#[derive(Debug)]
pub(super) struct Row {
    pub(super) cells: [Vec<Piece>; Column::COUNT],
    raw: [String; Column::COUNT],
    index_labels: index::Value,
    name_indent: usize,
    pub(super) record: ListRowRecord,
}

impl Row {
    /// Return searchable values and their positions in the complete displayed field.
    pub(super) fn searchable(&self, column: Column) -> (String, Vec<Range<usize>>) {
        let mut text = String::new();
        let mut values = Vec::new();
        for piece in &self.cells[column.position()] {
            if let Some(value) = &piece.value {
                values.push(text.len() + value.start..text.len() + value.end);
            }
            text.push_str(&piece.text);
        }
        if values.is_empty() {
            values.push(0..text.len());
        }
        (text, values)
    }

    /// Converts this semantic row into the shared `output::shared::mods::list::ListRow` model.
    pub(super) fn into_list_row(self) -> ListRow {
        ListRow {
            cells: self.cells.map(|cell| {
                cell.into_iter()
                    .map(|piece| StyledSegment {
                        text: piece.text,
                        tone: piece.style,
                    })
                    .collect()
            }),
            raw: self.raw,
            name_indent: self.name_indent,
            record: self.record,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn new(
        index: index::Value,
        raw_index: String,
        name: &str,
        modid: &str,
        version: &str,
        filename: Vec<Piece>,
        raw_filename: String,
        status: ModStatus,
        loaders: Vec<Piece>,
        raw_loaders: String,
        name_indent: usize,
        record: ListRowRecord,
    ) -> Self {
        let (status_label, status_paint) = match status {
            ModStatus::Enabled => ("enabled", Paint::Role(Role::Normal)),
            ModStatus::Disabled => ("disabled", Paint::Role(Role::Warning)),
        };
        Self {
            cells: [
                Vec::new(),
                vec![Piece::new(name, Paint::Role(Role::Primary))],
                vec![Piece::new(modid, Paint::Role(Role::Important))],
                vec![Piece::new(version, Paint::Role(Role::Secondary))],
                filename,
                vec![Piece::new(status_label, status_paint)],
                loaders,
            ],
            raw: [
                raw_index,
                name.to_owned(),
                modid.to_owned(),
                version.to_owned(),
                raw_filename,
                status_label.to_owned(),
                raw_loaders,
            ],
            index_labels: index,
            name_indent,
            record,
        }
    }
}

#[derive(Debug)]
pub(super) struct RowOptions<'a> {
    pub expanded: bool,
    pub paths: &'a PathArgs,
    pub index_type: IndexType,
}

pub(super) fn collect(files: &[ListedFile], options: &RowOptions<'_>) -> Vec<Row> {
    let mut rows = Vec::new();
    for (index, listed) in files.iter().enumerate() {
        append_rows(&mut rows, listed, index + 1, options);
    }
    index::align(&mut rows);
    rows
}

/// Build one file's rows with its original position preserved for interactive trees.
pub(super) fn for_file(file: &ListedFile, number: usize, options: &RowOptions<'_>) -> Vec<Row> {
    let mut rows = Vec::new();
    append_rows(&mut rows, file, number, options);
    index::align(&mut rows);
    rows
}

fn append_rows(rows: &mut Vec<Row>, listed: &ListedFile, number: usize, options: &RowOptions<'_>) {
    let file = &listed.scanned.file;
    let status = file.entry.status();
    let file_index = number.to_string();
    let outer_path = file.entry.path().to_string_lossy().into_owned();
    let outer_filename = file.entry.filename().to_owned();
    let all_failed_loaders: Vec<String> = listed
        .scanned
        .failures
        .iter()
        .map(|failure| failure.loader.as_str().to_owned())
        .collect();
    let multiple_loaders = file.metadata.len() + listed.scanned.failures.len() > 1;
    let mut indices = index::Formatter::new(options.index_type);
    let records: Vec<_> = file
        .metadata
        .iter()
        .enumerate()
        .flat_map(|(metadata_index, metadata)| {
            let prefix = if !multiple_loaders {
                file_index.clone()
            } else {
                format!("{file_index}-{}", metadata.loader.as_str())
            };
            mod_records::selected(metadata, metadata_index, &prefix, listed.records.as_deref())
        })
        .collect();
    if records.is_empty() {
        let mut loaders = vec![Piece::new("[unrecognized]", Paint::Role(Role::Muted))];
        if !listed.scanned.failures.is_empty() {
            loaders.push(failure_count(listed.scanned.failures.len()));
        }
        let (failed_loaders, error) = if options.expanded || listed.scanned.failures.is_empty() {
            (Vec::new(), None)
        } else {
            let summary = if listed.scanned.failures.len() == 1 {
                listed.scanned.failures[0].error.message.clone()
            } else {
                listed
                    .scanned
                    .failures
                    .iter()
                    .map(|f| format!("{}: {}", f.loader.as_str(), f.error.message))
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            (all_failed_loaders.clone(), Some(summary))
        };
        rows.push(Row::new(
            indices.file(number),
            file_index.clone(),
            file.entry.name(),
            "",
            "",
            filename(&[], &file.entry, options.paths),
            raw_filename(&[], &file.entry, options.paths),
            status,
            loaders,
            String::new(),
            0,
            ListRowRecord {
                index: file_index.clone(),
                name: file.entry.name().to_owned(),
                modid: None,
                version: None,
                path: outer_path.clone(),
                filename: outer_filename.clone(),
                source: Vec::new(),
                status,
                loaders: Vec::new(),
                failed_loaders,
                extra_declarations: 0,
                error,
            },
        ));
    }
    if options.expanded {
        for record in &records {
            let info = record.info;
            rows.push(Row::new(
                indices.record(record, number, multiple_loaders),
                record.index.clone(),
                &info.name,
                &info.modid,
                &info.version,
                filename(&record.source, &file.entry, options.paths),
                raw_filename(&record.source, &file.entry, options.paths),
                status,
                vec![loader_piece(record.loader)],
                record.loader.as_str().to_owned(),
                if matches!(options.index_type, IndexType::Tree) {
                    record.source.len() * 2
                } else {
                    0
                },
                ListRowRecord {
                    index: record.index.clone(),
                    name: info.name.clone(),
                    modid: Some(info.modid.clone()),
                    version: Some(info.version.clone()),
                    path: outer_path.clone(),
                    filename: outer_filename.clone(),
                    source: record.source.clone(),
                    status,
                    loaders: vec![record.loader.as_str().to_owned()],
                    failed_loaders: Vec::new(),
                    extra_declarations: 0,
                    error: None,
                },
            ));
        }
        for failure in &listed.scanned.failures {
            let raw_idx = format!("{number}-{}", failure.loader.as_str());
            rows.push(Row::new(
                indices.failure(number, failure.loader.as_str()),
                raw_idx.clone(),
                file.entry.name(),
                "",
                "",
                filename(&[], &file.entry, options.paths),
                raw_filename(&[], &file.entry, options.paths),
                status,
                vec![
                    loader_piece(failure.loader),
                    Piece::new(" [failed]", warning()),
                    Piece::new(
                        format!(" {}", failure.error.message),
                        Paint::Role(Role::Normal),
                    ),
                ],
                String::new(),
                0,
                ListRowRecord {
                    index: raw_idx,
                    name: file.entry.name().to_owned(),
                    modid: None,
                    version: None,
                    path: outer_path.clone(),
                    filename: outer_filename.clone(),
                    source: Vec::new(),
                    status,
                    loaders: Vec::new(),
                    failed_loaders: vec![failure.loader.as_str().to_owned()],
                    extra_declarations: 0,
                    error: Some(failure.error.message.clone()),
                },
            ));
        }
    } else if let Some(record) = records.first() {
        let loader = record.loader;
        let info = record.info;
        let mut loaders = vec![loader_piece(loader)];
        let mut raw_loaders = vec![loader.as_str()];
        if records.len() > 1 {
            loaders.push(Piece::new(
                format!(" (+{} mods)", records.len() - 1),
                Paint::Role(Role::Muted),
            ));
        }
        let mut displayed = HashSet::from([loader]);
        for record in records.iter().skip(1) {
            let loader = record.loader;
            if displayed.insert(loader) {
                loaders.push(space());
                loaders.push(loader_piece(loader));
                raw_loaders.push(loader.as_str());
            }
        }
        if !listed.scanned.failures.is_empty() {
            loaders.push(space());
            for (index, failure) in listed.scanned.failures.iter().enumerate() {
                if index > 0 {
                    loaders.push(space());
                }
                loaders.push(loader_piece(failure.loader));
            }
            loaders.push(failure_count(listed.scanned.failures.len()));
        }
        let json_loaders = raw_loaders.iter().map(|s| (*s).to_owned()).collect();
        rows.push(Row::new(
            indices.record(record, number, multiple_loaders),
            record.index.clone(),
            &info.name,
            &info.modid,
            &info.version,
            filename(&record.source, &file.entry, options.paths),
            raw_filename(&record.source, &file.entry, options.paths),
            status,
            loaders,
            raw_loaders.join(","),
            if matches!(options.index_type, IndexType::Tree) {
                record.source.len() * 2
            } else {
                0
            },
            ListRowRecord {
                index: record.index.clone(),
                name: info.name.clone(),
                modid: Some(info.modid.clone()),
                version: Some(info.version.clone()),
                path: outer_path,
                filename: outer_filename,
                source: record.source.clone(),
                status,
                loaders: json_loaders,
                failed_loaders: all_failed_loaders,
                extra_declarations: records.len().saturating_sub(1),
                error: None,
            },
        ));
    }
}

fn raw_filename(source: &[String], entry: &ModEntry, paths: &PathArgs) -> String {
    paths
        .parts_with_filename(entry.path(), source, entry.filename())
        .join("!")
}

fn filename(source: &[String], entry: &ModEntry, paths: &PathArgs) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for (index, part) in paths
        .parts_with_filename(entry.path(), source, entry.filename())
        .into_iter()
        .enumerate()
    {
        if index > 0 {
            pieces.push(Piece::new("!", Paint::Role(Role::Important)));
        }
        pieces.push(Piece::new(part, Paint::Role(Role::Muted)));
    }
    pieces
}

fn loader_piece(loader: ModLoaderKind) -> Piece {
    let mut piece = Piece::new(
        format!("[{}]", loader.name()),
        loader_style(loader.as_str()),
    );
    piece.value = Some(1..piece.text.len() - 1);
    piece
}

fn loader_style(id: &str) -> Paint {
    Paint::Loader(id.to_owned())
}

fn warning() -> Paint {
    Paint::Role(Role::Warning)
}
fn space() -> Piece {
    Piece::new(" ", Paint::Plain)
}
fn failure_count(count: usize) -> Piece {
    Piece::new(format!(" (+{count} failed)"), warning())
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, sync::Arc};

    use clap::Parser;
    use kacco::operations::mods::loading::{
        scan::{FailedIdentification, ScannedFile},
        selection::SelectedFile,
    };
    use kacco_exec::error::ErrorReport;
    use kacco_lib::local::mcmod::{ModFile, ModInfo, ModMeta, NestedModMeta};

    use super::*;
    use crate::output::{ToTsv, shared::mods::list::Output};

    #[derive(Parser)]
    struct PathCli {
        #[command(flatten)]
        paths: PathArgs,
    }

    fn path_args(style: &str) -> PathArgs {
        PathCli::parse_from(["test", "--path-style", style]).paths
    }

    fn mod_info(name: &str, modid: &str, version: &str) -> ModInfo {
        ModInfo {
            name: name.into(),
            modid: modid.into(),
            version: version.into(),
            dependencies: Vec::new(),
        }
    }

    #[test]
    fn rows_project_losslessly_into_tsv_and_12_field_json() {
        let disabled = SelectedFile {
            scanned: Arc::new(ScannedFile {
                file: ModFile {
                    entry: ModEntry::new(PathBuf::from("mods/pack\\alpha.jar.disabled")).unwrap(),
                    metadata: vec![
                        ModMeta {
                            loader: ModLoaderKind::Fabric,
                            mods: vec![mod_info("Alpha\tMod", "alpha_id", "1.2.3\nbeta")],
                            nested: vec![NestedModMeta {
                                path: "META-INF/jars/child.jar".into(),
                                meta: ModMeta {
                                    loader: ModLoaderKind::Fabric,
                                    mods: vec![mod_info("Nested Child", "nested_id", "0.9.0")],
                                    nested: Vec::new(),
                                },
                            }],
                        },
                        ModMeta {
                            loader: ModLoaderKind::Forge,
                            mods: vec![mod_info("Alpha Forge", "alpha_id", "1.2.3")],
                            nested: Vec::new(),
                        },
                    ],
                },
                failures: vec![FailedIdentification {
                    loader: ModLoaderKind::NeoForge,
                    error: ErrorReport::capture(&anyhow::anyhow!("corrupt toml")),
                }],
            }),
            records: None,
        };
        let unrecognized = SelectedFile {
            scanned: Arc::new(ScannedFile {
                file: ModFile {
                    entry: ModEntry::new(PathBuf::from("mods/plain.jar")).unwrap(),
                    metadata: Vec::new(),
                },
                failures: Vec::new(),
            }),
            records: None,
        };
        let files = [disabled, unrecognized];
        let paths = path_args("full");

        // Compact + Tree: TSV strips brackets/indentation and JSON preserves extra_declarations + failed_loaders.
        let compact_rows: Vec<_> = collect(
            &files,
            &RowOptions {
                expanded: false,
                paths: &paths,
                index_type: IndexType::Tree,
            },
        )
        .into_iter()
        .map(Row::into_list_row)
        .collect();
        let compact_out = Output {
            rows: &compact_rows,
            columns: &Column::ALL,
            width: None,
            ignored: 0,
            ignored_filenames: &[],
            cache: None,
        };
        let mut tsv_buf = Vec::new();
        compact_out.to_tsv(&mut tsv_buf, &Column::ALL, true).unwrap();
        assert_eq!(
            String::from_utf8(tsv_buf).unwrap(),
            concat!(
                "index\tname\tmodid\tversion\tfilename\tstatus\tloaders\n",
                "1-fabric\tAlpha\\tMod\talpha_id\t1.2.3\\nbeta\tmods/pack\\\\alpha.jar.disabled\tdisabled\tfabric,forge\n",
                "2\tplain\t\t\tmods/plain.jar\tenabled\t\n",
            )
        );
        let mut json_buf = Vec::new();
        crate::output::json::write_value(&mut json_buf, &compact_out).unwrap();
        let json_val: serde_json::Value = serde_json::from_slice(&json_buf).unwrap();
        assert_eq!(json_val[0]["extra_declarations"], 2);
        assert_eq!(json_val[0]["failed_loaders"], serde_json::json!(["neoforge"]));
        assert!(json_val[0]["error"].is_null());

        // Expanded + Tree: nested rows keep outer archive's disabled status; failure row carries error.
        let expanded_rows: Vec<_> = collect(
            &files[..1],
            &RowOptions {
                expanded: true,
                paths: &paths,
                index_type: IndexType::Tree,
            },
        )
        .into_iter()
        .map(Row::into_list_row)
        .collect();
        let expanded_out = Output {
            rows: &expanded_rows,
            columns: &Column::ALL,
            width: None,
            ignored: 0,
            ignored_filenames: &[],
            cache: None,
        };
        let mut tsv_buf = Vec::new();
        expanded_out
            .to_tsv(&mut tsv_buf, &Column::ALL, false)
            .unwrap();
        let expanded = String::from_utf8(tsv_buf).unwrap();
        let lines: Vec<Vec<&str>> = expanded.lines().map(|l| l.split('\t').collect()).collect();
        assert_eq!(lines.len(), 4);
        assert_eq!(
            lines[1],
            vec![
                "1-fabric+1",
                "Nested Child",
                "nested_id",
                "0.9.0",
                "mods/pack\\\\alpha.jar.disabled!META-INF/jars/child.jar",
                "disabled",
                "fabric",
            ]
        );
        assert_eq!(lines[3][0], "1-neoforge");
        assert_eq!(lines[3][5], "disabled");
        assert_eq!(lines[3][6], "");

        let mut exp_json_buf = Vec::new();
        crate::output::json::write_value(&mut exp_json_buf, &expanded_out).unwrap();
        let exp_json: serde_json::Value = serde_json::from_slice(&exp_json_buf).unwrap();
        assert_eq!(exp_json[1]["source"], serde_json::json!(["META-INF/jars/child.jar"]));
        assert_eq!(exp_json[1]["path"], "mods/pack\\alpha.jar.disabled");
        assert_eq!(exp_json[3]["failed_loaders"], serde_json::json!(["neoforge"]));
        assert_eq!(exp_json[3]["error"], "corrupt toml");
    }
}
