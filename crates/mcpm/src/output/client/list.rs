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
