//! Shared output contract (`Console`, `JSON`) and mod metadata declaration rendering for
//! standalone and server-scoped `mods info` (and cached metadata viewers).

use std::{
    io::{self, Write},
    path::Path,
};

use kacco::operations::mods::loading::inspection::File;
use kacco_lib::local::{
    cache::mods::meta::CachedIdentification,
    mcmod::{CachedModMeta, ModInfo, ModMeta},
};

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson, shared::mods::meta::format_dependency},
};

/// Supported output modes for `mods info` (`Console` on TTY and non-TTY; explicit `JSON`, no TSV).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Stable JSON wire specifications for `mods info --json`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, shared::mods::meta};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level element of `mods info --json` array.
        pub(crate) struct InfoFile {
            path: String,
            filename: String,
            enabled: bool,
            metadata: [Metadata {
                loader: String,
                loader_name: String,
                records: [Record {
                    info: {
                        name: String,
                        modid: String,
                        version: String,
                        dependencies: [meta::json::Dependency],
                    },
                    source: [String],
                }],
            }],
            failed_loaders: [String],
        }
    }

    impl JsonOutput for InfoFile {}
}

/// Borrowed mod declaration with its nested archive source chain.
pub(crate) struct Declaration<'a> {
    pub(crate) info: &'a ModInfo,
    pub(crate) source: Vec<&'a str>,
}

/// Keeps unchecked results distinct from successful cached non-recognition.
enum Content<'a> {
    Missing,
    Unrecognized,
    Recognized(Vec<Declaration<'a>>),
}

/// Borrowed display view for runtime, cached, and selected mod declarations.
pub(crate) struct View<'a> {
    loader: &'a str,
    loader_name: &'a str,
    content: Content<'a>,
}

impl<'a> View<'a> {
    /// Adapts selected declarations received by `mods info`, including over Remote.
    pub(crate) fn declarations(
        loader: &'a str,
        loader_name: &'a str,
        declarations: impl IntoIterator<Item = Declaration<'a>>,
    ) -> Self {
        let records: Vec<_> = declarations.into_iter().collect();
        Self {
            loader,
            loader_name,
            content: if records.is_empty() {
                Content::Missing
            } else {
                Content::Recognized(records)
            },
        }
    }

    /// Uses the cache owner's typed result rather than interpreting storage nulls.
    pub(crate) fn cached(loader: &'a str, result: CachedIdentification<'a>) -> Self {
        match result {
            CachedIdentification::Recognized(meta) => Self::from(meta),
            CachedIdentification::Unrecognized => Self {
                loader,
                loader_name: loader,
                content: Content::Unrecognized,
            },
            CachedIdentification::Missing => Self {
                loader,
                loader_name: loader,
                content: Content::Missing,
            },
        }
    }
}

impl<'a> From<&'a ModMeta> for View<'a> {
    fn from(meta: &'a ModMeta) -> Self {
        let mut records = Vec::new();
        append(Tree::Runtime(meta), &mut Vec::new(), &mut records);
        Self::declarations(meta.loader.as_str(), meta.loader.name(), records)
    }
}

impl<'a> From<&'a CachedModMeta> for View<'a> {
    fn from(meta: &'a CachedModMeta) -> Self {
        let mut records = Vec::new();
        append(Tree::Cached(meta), &mut Vec::new(), &mut records);
        Self {
            loader: &meta.loader,
            loader_name: &meta.loader,
            content: Content::Recognized(records),
        }
    }
}

enum Tree<'a> {
    Runtime(&'a ModMeta),
    Cached(&'a CachedModMeta),
}

fn append<'a>(tree: Tree<'a>, source: &mut Vec<&'a str>, records: &mut Vec<Declaration<'a>>) {
    let mods = match tree {
        Tree::Runtime(meta) => &meta.mods,
        Tree::Cached(meta) => &meta.mods,
    };
    records.extend(mods.iter().map(|info| Declaration {
        info,
        source: source.clone(),
    }));
    match tree {
        Tree::Runtime(meta) => {
            for child in &meta.nested {
                source.push(&child.path);
                append(Tree::Runtime(&child.meta), source, records);
                source.pop();
            }
        }
        Tree::Cached(meta) => {
            for child in &meta.nested {
                source.push(&child.path);
                append(Tree::Cached(&child.meta), source, records);
                source.pop();
            }
        }
    }
}

/// Renders one loader's declarations (runtime or cached) into a `ConsoleWriter` using `style`.
pub(crate) fn write_meta_styled<'a>(
    out: &mut ConsoleWriter<'_>,
    path: &Path,
    metadata: impl Into<View<'a>>,
    style: &OutputStyle,
) -> io::Result<()> {
    let metadata = metadata.into();
    if matches!(&metadata.content, Content::Missing) {
        return Ok(());
    }
    writeln!(
        out,
        "\n{}{}",
        style.muted("Loader: "),
        style.loader(metadata.loader, &text(metadata.loader_name))
    )?;
    let mut out = out.subwriter();
    let Content::Recognized(records) = &metadata.content else {
        writeln!(out, "{}", style.muted("Identification: not recognized"))?;
        return Ok(());
    };
    for (index, item) in records.iter().enumerate() {
        if index > 0 {
            writeln!(out)?;
        }
        let info = item.info;
        writeln!(
            out,
            "{}{}",
            style.muted("Name: "),
            style.primary(text(&info.name))
        )?;
        writeln!(
            out,
            "{}{}",
            style.muted("ID: "),
            style.important(text(&info.modid))
        )?;
        writeln!(
            out,
            "{}{}",
            style.muted("Version: "),
            style.secondary(text(&info.version))
        )?;
        let source = std::iter::once(text(&path.to_string_lossy()))
            .chain(item.source.iter().map(|part| text(part)))
            .map(|part| style.muted(part))
            .collect::<Vec<_>>()
            .join(&style.important("!"));
        writeln!(out, "{}{source}", style.muted("Source: "))?;
        if info.dependencies.is_empty() {
            writeln!(out, "{}", style.muted("Dependencies: none"))?;
        } else {
            writeln!(out, "{}", style.important("Dependencies:"))?;
            let mut out = out.subwriter();
            for dependency in &info.dependencies {
                writeln!(out, "{}", format_dependency(dependency, style))?;
            }
        }
    }
    Ok(())
}

/// Streaming Console model for one inspected file in `mods info`.
pub(crate) struct FileConsole<'a> {
    pub(crate) file: &'a File,
}

impl ToConsole for FileConsole<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut out = ConsoleWriter::new(out);
        writeln!(
            out,
            "{}",
            style.muted(format!("File: {}", text(&self.file.path)))
        )?;
        let status = if self.file.enabled {
            "enabled"
        } else {
            "disabled"
        };
        writeln!(out, "{}", style.muted(format!("Status: {status}")))?;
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
        let path = Path::new(&self.file.path);
        for metadata in &self.file.metadata {
            write_meta_styled(
                &mut out,
                path,
                View::declarations(
                    &metadata.loader,
                    &metadata.loader_name,
                    metadata.records.iter().map(|item| Declaration {
                        info: &item.info,
                        source: item.source.iter().map(String::as_str).collect(),
                    }),
                ),
                &style,
            )?;
        }
        Ok(())
    }
}

/// Unified batch output model for `mods info` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) files: &'a [File],
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let mut written = false;
        for file in self.files {
            if file.metadata.is_empty() && file.failed_loaders.is_empty() {
                continue;
            }
            if written {
                writeln!(out)?;
            }
            FileConsole { file }.to_console(out, mode)?;
            written = true;
        }
        Ok(())
    }
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::InfoFile>;

    fn to_json(&self) -> Self::Spec {
        self.files.iter().map(file_to_json).collect()
    }
}

fn file_to_json(file: &File) -> json::InfoFile {
    json::InfoFile {
        path: file.path.clone(),
        filename: file.filename.clone(),
        enabled: file.enabled,
        metadata: file
            .metadata
            .iter()
            .map(|meta| json::info_file::Metadata {
                loader: meta.loader.clone(),
                loader_name: meta.loader_name.clone(),
                records: meta
                    .records
                    .iter()
                    .map(|record| json::info_file::metadata::Record {
                        info: json::info_file::metadata::record::Info {
                            name: record.info.name.clone(),
                            modid: record.info.modid.clone(),
                            version: record.info.version.clone(),
                            dependencies: record
                                .info
                                .dependencies
                                .iter()
                                .map(ToJson::to_json)
                                .collect(),
                        },
                        source: record.source.clone(),
                    })
                    .collect(),
            })
            .collect(),
        failed_loaders: file.failed_loaders.clone(),
    }
}

/// Writes the compact JSON array for `mods info --json` via the single JSON gateway.
pub(crate) fn write_json(out: &mut impl Write, files: &[File]) -> io::Result<()> {
    crate::output::json::write_value(out, &Output { files })
}

#[cfg(test)]
mod tests {
    use kacco::operations::mods::loading::inspection::{Declaration as InspDecl, Metadata};
    use kacco_lib::local::mcmod::{
        VersionConstraint, VersionOperator,
        dependency::{Dependency, DependencyKind, DependencySide},
    };

    use super::*;

    #[test]
    fn info_json_and_plain_console_preserve_nested_declarations_and_failed_loaders() {
        let multi = File {
            path: "mods/example.jar".into(),
            filename: "example.jar".into(),
            enabled: true,
            metadata: vec![Metadata {
                loader: "fabric".into(),
                loader_name: "Fabric".into(),
                records: vec![InspDecl {
                    info: ModInfo {
                        name: "Example".into(),
                        modid: "example".into(),
                        version: "1.0.0".into(),
                        dependencies: vec![Dependency {
                            id: "fabric-api".into(),
                            kind: DependencyKind::Required,
                            version_requirement: VersionConstraint::Compare {
                                operator: VersionOperator::GreaterOrEqual,
                                version: "0.100.0".into(),
                            },
                            side: Some(DependencySide::Client),
                            ordering: None,
                            reason: None,
                        }],
                    },
                    source: vec!["META-INF/jars/nested.jar".into()],
                }],
            }],
            failed_loaders: vec!["forge".into()],
        };
        let failed_only = File {
            path: "mods/broken.jar.disabled".into(),
            filename: "broken.jar.disabled".into(),
            enabled: false,
            metadata: Vec::new(),
            failed_loaders: vec!["neoforge".into()],
        };

        let files = [multi, failed_only];
        let mut json_out = Vec::new();
        write_json(&mut json_out, &files).unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&json_out).unwrap();
        let arr = parsed.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["path"], "mods/example.jar");
        assert_eq!(arr[0]["enabled"], true);
        assert_eq!(
            arr[0]["metadata"][0]["records"][0]["source"],
            serde_json::json!(["META-INF/jars/nested.jar"])
        );
        let dep = &arr[0]["metadata"][0]["records"][0]["info"]["dependencies"][0];
        assert_eq!(dep["kind"], "required");
        assert_eq!(dep["side"], "client");
        assert!(dep["ordering"].is_null());
        assert!(dep["reason"].is_null());
        assert_eq!(
            dep["version_requirement"],
            serde_json::json!({
                "type": "compare",
                "value": { "operator": "greater_or_equal", "version": "0.100.0" }
            })
        );
        assert_eq!(arr[0]["failed_loaders"], serde_json::json!(["forge"]));
        assert_eq!(arr[1]["path"], "mods/broken.jar.disabled");
        assert_eq!(arr[1]["enabled"], false);
        assert_eq!(arr[1]["metadata"], serde_json::json!([]));
        assert_eq!(arr[1]["failed_loaders"], serde_json::json!(["neoforge"]));

        // Plain Console includes both files (including failed_loaders-only) with zero ANSI escapes.
        let mut plain = Vec::new();
        Output { files: &files }
            .to_console(&mut plain, ConsoleMode::Plain)
            .unwrap();
        let plain_str = String::from_utf8(plain).unwrap();
        assert!(!plain_str.contains("\x1b["));
        assert!(plain_str.contains("Identification: incomplete (failed loaders: forge)"));
        assert!(plain_str.contains("File: mods/broken.jar.disabled"));
        assert!(plain_str.contains("Identification: incomplete (failed loaders: neoforge)"));
    }
}
