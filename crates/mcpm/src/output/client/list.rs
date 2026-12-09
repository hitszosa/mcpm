//! Unified output contract for `mcpmc list` (`Console`, `TSV`, and `JSON`).

// Imports

use std::io::{self, Write};

use clap::ValueEnum;
use kacco_exec::error::ErrorReport;
use kacco_lib::local::mc::client::{BrokenVersion, MinecraftModLoader, NormalVersion};

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{
        ConsoleMode, ModeSpec, ToConsole, ToJson, ToTsv, TsvColumn, shared::error, tsv,
    },
};

/// Supported output modes for `mcpmc list` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Selectable columns for `mcpmc list` in TSV and explicit-column Console output.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum, Debug)]
#[value(rename_all = "snake_case")]
pub(crate) enum ListColumn {
    Index,
    Name,
    State,
    Loaders,
    Detail,
}

impl ListColumn {
    pub(crate) const DEFAULTS: &'static [Self] = Self::ALL;

    pub(crate) const fn letter(self) -> char {
        match self {
            Self::Index => 'I',
            Self::Name => 'N',
            Self::State => 'S',
            Self::Loaders => 'L',
            Self::Detail => 'D',
        }
    }
}

impl TsvColumn for ListColumn {
    const ALL: &'static [Self] = &[
        Self::Index,
        Self::Name,
        Self::State,
        Self::Loaders,
        Self::Detail,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::Name => "name",
            Self::State => "state",
            Self::Loaders => "loaders",
            Self::Detail => "detail",
        }
    }
}

/// Inspection state of one client profile directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProfileState {
    Normal,
    Broken,
    Failed,
}

impl ProfileState {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Broken => "broken",
            Self::Failed => "failed",
        }
    }
}

/// Frontend-owned loader view decoupled from `kacco_lib`.
#[derive(Debug)]
pub(crate) struct LoaderEntry {
    pub(crate) id: &'static str,
    pub(crate) display_name: &'static str,
    pub(crate) version: String,
}

/// Single source of truth for one inspected profile across Console, TSV, and JSON.
#[derive(Debug)]
pub(crate) struct ProfileEntry {
    pub(crate) index: usize,
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) state: ProfileState,
    pub(crate) modded: Option<bool>,
    pub(crate) loaders: Vec<LoaderEntry>,
    pub(crate) detail: Option<String>,
    pub(crate) error: Option<error::json::Error>,
}

impl ProfileEntry {
    pub(crate) fn from_normal(
        index: usize,
        version: &NormalVersion,
        loaders: &[MinecraftModLoader],
    ) -> Self {
        let is_modded = !loaders.is_empty() || version.is_modded();
        let detail = if loaders.is_empty() {
            Some(if is_modded { "unrecognized" } else { "vanilla" }.to_owned())
        } else {
            None
        };
        Self {
            index,
            name: version.name().to_owned(),
            path: version.path().to_string_lossy().into_owned(),
            state: ProfileState::Normal,
            modded: Some(is_modded),
            loaders: loaders
                .iter()
                .map(|loader| LoaderEntry {
                    id: loader.loader.as_str(),
                    display_name: loader.loader.name(),
                    version: loader.version.clone(),
                })
                .collect(),
            detail,
            error: None,
        }
    }

    pub(crate) fn from_broken(index: usize, version: &BrokenVersion) -> Self {
        let report = ErrorReport::capture_std(version.error());
        let err = error::json::Error::from_report(&report, false, Vec::new());
        let detail = error_summary(&err).to_owned();
        Self {
            index,
            name: version.name().to_owned(),
            path: version.path().to_string_lossy().into_owned(),
            state: ProfileState::Broken,
            modded: None,
            loaders: Vec::new(),
            detail: Some(detail),
            error: Some(err),
        }
    }

    pub(crate) fn from_failed(
        index: usize,
        version: &NormalVersion,
        err: error::json::Error,
    ) -> Self {
        let detail = error_summary(&err).to_owned();
        Self {
            index,
            name: version.name().to_owned(),
            path: version.path().to_string_lossy().into_owned(),
            state: ProfileState::Failed,
            modded: None,
            loaders: Vec::new(),
            detail: Some(detail),
            error: Some(err),
        }
    }
}

/// Unified non-interactive output model for `mcpmc list` (`Console`, `TSV`, `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) entries: &'a [ProfileEntry],
    /// Present when `-C`, `--columns`, or `--column` was explicitly passed for Console output.
    pub(crate) explicit_columns: Option<&'a [ListColumn]>,
}

/// Stable JSON wire specifications for `mcpmc list --json`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, shared::error};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// One profile element in the top-level JSON array emitted by `mcpmc list --json`.
        pub(crate) struct Profile {
            index: usize,
            name: String,
            path: String,
            state: #[serde(rename_all = "snake_case")] enum {
                Normal,
                Broken,
                Failed,
            },
            modded: Option<bool>,
            loaders: [Loader {
                loader: String,
                version: String,
            }],
            detail: Option<String>,
            error: Option<error::json::Error>,
        }
    }

    impl JsonOutput for Profile {}
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::Profile>;

    fn to_json(&self) -> Self::Spec {
        use json::profile::{Loader, State};

        self.entries
            .iter()
            .map(|entry| json::Profile {
                index: entry.index,
                name: entry.name.clone(),
                path: entry.path.clone(),
                state: match entry.state {
                    ProfileState::Normal => State::Normal,
                    ProfileState::Broken => State::Broken,
                    ProfileState::Failed => State::Failed,
                },
                modded: entry.modded,
                loaders: entry
                    .loaders
                    .iter()
                    .map(|loader| Loader {
                        loader: loader.id.to_owned(),
                        version: loader.version.clone(),
                    })
                    .collect(),
                detail: entry.detail.clone(),
                error: entry.error.clone(),
            })
            .collect()
    }
}

impl ToTsv for Output<'_> {
    type Column = ListColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        tsv::write_columns_header(out, headers, columns)?;
        for entry in self.entries {
            let index = entry.index.to_string();
            let loaders = format_loaders_raw(&entry.loaders);
            tsv::write_columns_row(out, columns, |col| match col {
                ListColumn::Index => index.as_str(),
                ListColumn::Name => entry.name.as_str(),
                ListColumn::State => entry.state.as_str(),
                ListColumn::Loaders => loaders.as_str(),
                ListColumn::Detail => entry.detail.as_deref().unwrap_or(""),
            })?;
        }
        Ok(())
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Interactive => write_console_interactive(out, self),
            ConsoleMode::Plain => write_console_plain(out, self),
        }
    }
}

fn write_console_interactive(out: &mut impl Write, output: &Output<'_>) -> io::Result<()> {
    let style = OutputStyle::new();
    let width = textwrap::termwidth().max(1);
    for entry in output.entries {
        let state = entry.state.as_str();
        let name = text(&entry.name);
        let detail = text(entry.detail.as_deref().unwrap_or(""));
        if let Some(selected) = output.explicit_columns {
            let mut writer = ConsoleWriter::new(out);
            let styled: Vec<_> = selected
                .iter()
                .map(|column| match column {
                    ListColumn::Index => style.muted(entry.index),
                    ListColumn::Name => style.primary(&name),
                    ListColumn::State => match entry.state {
                        ProfileState::Normal => style.success(state),
                        ProfileState::Broken => style.danger(state),
                        ProfileState::Failed => style.warning(state),
                    },
                    ListColumn::Loaders => entry
                        .loaders
                        .iter()
                        .map(|loader| {
                            format!(
                                "{} {}",
                                style.loader(loader.id, &text(loader.display_name)),
                                style.secondary(text(&loader.version))
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                    ListColumn::Detail => style.muted(&detail),
                })
                .collect();
            for line in textwrap::wrap(&styled.join("  "), width) {
                writeln!(writer, "{line}")?;
            }
            continue;
        }
        let badge = format!("[{state}]");
        let badge = match entry.state {
            ProfileState::Normal => style.success(badge),
            ProfileState::Broken => style.danger(badge),
            ProfileState::Failed => style.warning(badge),
        };
        let mut writer = ConsoleWriter::new(out);
        writeln!(
            writer,
            "{}  {}  {badge}",
            style.muted(entry.index),
            style.primary(name)
        )?;
        let mut sub = writer.subwriter();
        if !entry.loaders.is_empty() {
            for loader in &entry.loaders {
                writeln!(
                    sub,
                    "{}{} {}",
                    style.muted("Loader: "),
                    style.loader(loader.id, &text(loader.display_name)),
                    style.secondary(text(&loader.version))
                )?;
            }
        } else {
            let label = match entry.state {
                ProfileState::Normal => "Loader: ",
                ProfileState::Broken => "Reason: ",
                ProfileState::Failed => "Error: ",
            };
            let indentation = " ".repeat(label.len());
            let options = textwrap::Options::new(width.saturating_sub(2).max(1))
                .initial_indent(label)
                .subsequent_indent(&indentation)
                .word_splitter(textwrap::WordSplitter::NoHyphenation);
            for line in textwrap::wrap(&detail, options) {
                writeln!(
                    sub,
                    "{}",
                    match entry.state {
                        ProfileState::Normal => style.loader("vanilla", &line),
                        ProfileState::Broken | ProfileState::Failed => style.warning(line),
                    }
                )?;
            }
        }
    }
    Ok(())
}

fn write_console_plain(out: &mut impl Write, output: &Output<'_>) -> io::Result<()> {
    for entry in output.entries {
        let state = entry.state.as_str();
        let name = text(&entry.name);
        let detail = text(entry.detail.as_deref().unwrap_or(""));
        if let Some(selected) = output.explicit_columns {
            let values: Vec<_> = selected
                .iter()
                .map(|column| match column {
                    ListColumn::Index => entry.index.to_string(),
                    ListColumn::Name => name.clone(),
                    ListColumn::State => state.to_owned(),
                    ListColumn::Loaders => entry
                        .loaders
                        .iter()
                        .map(|loader| {
                            format!("{} {}", text(loader.display_name), text(&loader.version))
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                    ListColumn::Detail => detail.clone(),
                })
                .collect();
            writeln!(out, "{}", values.join("  "))?;
            continue;
        }
        let mut writer = ConsoleWriter::new(out);
        writeln!(writer, "{}  {name}  [{state}]", entry.index)?;
        let mut sub = writer.subwriter();
        if !entry.loaders.is_empty() {
            for loader in &entry.loaders {
                writeln!(
                    sub,
                    "loader: {} {}",
                    text(loader.display_name),
                    text(&loader.version)
                )?;
            }
        } else {
            let label = match entry.state {
                ProfileState::Normal => "loader",
                ProfileState::Broken => "reason",
                ProfileState::Failed => "error",
            };
            writeln!(sub, "{label}: {detail}")?;
        }
    }
    Ok(())
}

fn format_loaders_raw(loaders: &[LoaderEntry]) -> String {
    loaders
        .iter()
        .map(|loader| format!("{} {}", loader.display_name, loader.version))
        .collect::<Vec<_>>()
        .join(", ")
}

fn error_summary(err: &error::json::Error) -> &str {
    if err.message.is_empty() {
        "independent failures"
    } else {
        &err.message
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entries() -> Vec<ProfileEntry> {
        let broken_err = error::json::Error {
            remote: false,
            message: "failed to parse manifest \"/very/long/path/to/.minecraft/versions/broken-pack/broken-pack.json\"".to_owned(),
            causes: vec!["expected value at line 1 column 1".to_owned()],
            branches: Vec::new(),
            tips: Vec::new(),
        };
        let failed_err = error::json::Error {
            remote: false,
            message: "loader detection failed".to_owned(),
            causes: vec!["corrupt library coordinate".to_owned()],
            branches: Vec::new(),
            tips: Vec::new(),
        };
        vec![
            ProfileEntry {
                index: 1,
                name: "1.21.1".to_owned(),
                path: "/mc/versions/1.21.1".to_owned(),
                state: ProfileState::Normal,
                modded: Some(false),
                loaders: Vec::new(),
                detail: Some("vanilla".to_owned()),
                error: None,
            },
            ProfileEntry {
                index: 2,
                name: "1.21.1-fabric".to_owned(),
                path: "/mc/versions/1.21.1-fabric".to_owned(),
                state: ProfileState::Normal,
                modded: Some(true),
                loaders: vec![LoaderEntry {
                    id: "fabric",
                    display_name: "Fabric",
                    version: "0.16.9".to_owned(),
                }],
                detail: None,
                error: None,
            },
            ProfileEntry {
                index: 3,
                name: "broken-pack".to_owned(),
                path: "/mc/versions/broken-pack".to_owned(),
                state: ProfileState::Broken,
                modded: None,
                loaders: Vec::new(),
                detail: Some(broken_err.message.clone()),
                error: Some(broken_err),
            },
            ProfileEntry {
                index: 4,
                name: "failed-pack".to_owned(),
                path: "/mc/versions/failed-pack".to_owned(),
                state: ProfileState::Failed,
                modded: None,
                loaders: Vec::new(),
                detail: Some(failed_err.message.clone()),
                error: Some(failed_err),
            },
        ]
    }

    #[test]
    fn json_contract_serializes_all_three_states_without_omitting_keys() {
        let entries = sample_entries();
        let output = Output {
            entries: &entries,
            explicit_columns: None,
        };
        let mut buf = Vec::new();
        crate::output::json::write_value(&mut buf, &output).unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&buf).unwrap();
        let arr = parsed.as_array().unwrap();
        assert_eq!(arr.len(), 4);

        // Normal vanilla: modded=false, loaders=[], detail="vanilla", error=null
        assert_eq!(arr[0]["index"], 1);
        assert_eq!(arr[0]["name"], "1.21.1");
        assert_eq!(arr[0]["path"], "/mc/versions/1.21.1");
        assert_eq!(arr[0]["state"], "normal");
        assert_eq!(arr[0]["modded"], false);
        assert_eq!(arr[0]["loaders"], serde_json::json!([]));
        assert_eq!(arr[0]["detail"], "vanilla");
        assert!(arr[0]["error"].is_null());

        // Normal fabric: modded=true, loaders=[{loader, version}], detail=null, error=null
        assert_eq!(arr[1]["modded"], true);
        assert_eq!(
            arr[1]["loaders"],
            serde_json::json!([{ "loader": "fabric", "version": "0.16.9" }])
        );
        assert!(arr[1]["detail"].is_null());
        assert!(arr[1]["error"].is_null());

        // Broken & failed embed full ErrorJson
        assert_eq!(arr[2]["state"], "broken");
        assert!(arr[2]["modded"].is_null());
        assert_eq!(arr[2]["error"]["remote"], false);
        assert_eq!(arr[2]["error"]["causes"][0], "expected value at line 1 column 1");

        assert_eq!(arr[3]["state"], "failed");
        assert!(arr[3]["modded"].is_null());
        assert_eq!(arr[3]["error"]["message"], "loader detection failed");
    }

    #[test]
    fn tsv_projects_selected_columns_with_optional_headers() {
        let entries = sample_entries();
        let output = Output {
            entries: &entries,
            explicit_columns: None,
        };
        let cols = [ListColumn::Name, ListColumn::State, ListColumn::Loaders];
        let mut buf = Vec::new();
        output.to_tsv(&mut buf, &cols, true).unwrap();
        let text = String::from_utf8(buf).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(
            lines,
            vec![
                "name\tstate\tloaders",
                "1.21.1\tnormal\t",
                "1.21.1-fabric\tnormal\tFabric 0.16.9",
                "broken-pack\tbroken\t",
                "failed-pack\tfailed\t",
            ]
        );
    }

    #[test]
    fn plain_console_has_no_ansi_and_never_wraps_long_lines() {
        let entries = sample_entries();
        let output = Output {
            entries: &entries,
            explicit_columns: None,
        };
        let mut buf = Vec::new();
        output.to_console(&mut buf, ConsoleMode::Plain).unwrap();
        let rendered = String::from_utf8(buf).unwrap();
        assert!(!rendered.contains("\x1b["));
        assert!(rendered.contains("  loader: vanilla\n"));
        assert!(rendered.contains("  loader: Fabric 0.16.9\n"));
        assert!(rendered.contains(
            "  reason: failed to parse manifest \"/very/long/path/to/.minecraft/versions/broken-pack/broken-pack.json\"\n"
        ));
        assert!(rendered.contains("  error: loader detection failed\n"));

        // Explicit columns emit one unwrapped line per profile.
        let cols = [ListColumn::Name, ListColumn::Detail];
        let explicit = Output {
            entries: &entries[2..3],
            explicit_columns: Some(&cols),
        };
        let mut explicit_buf = Vec::new();
        explicit
            .to_console(&mut explicit_buf, ConsoleMode::Plain)
            .unwrap();
        let explicit_str = String::from_utf8(explicit_buf).unwrap();
        assert_eq!(explicit_str.lines().count(), 1);
        assert!(explicit_str.starts_with("broken-pack  failed to parse manifest"));
    }
}
