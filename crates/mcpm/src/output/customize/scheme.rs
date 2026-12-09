//! Output contracts for `customize scheme {list,use,create,rename,delete}`.

use std::io::{self, Write};

use clap::ValueEnum;

use crate::{
    display::style::{OutputStyle, text},
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson, ToTsv, TsvColumn, tsv},
    theme::Color,
};

/// Supported output modes for `customize scheme list` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const LIST_MODE: ModeSpec = ModeSpec::table();

/// Supported output modes for `customize scheme use|create|rename|delete` (`Console` and `JSON`).
pub(crate) const ACTION_MODE: ModeSpec = ModeSpec::console_json();

/// Selectable TSV columns for `customize scheme list`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum SchemeColumn {
    Id,
    Name,
    Active,
    Bundled,
    Types,
    Primary,
    Secondary,
}

impl SchemeColumn {
    /// Default TSV columns when neither `--columns` nor `--column` is specified.
    pub(crate) const DEFAULTS: &'static [Self] = &[Self::Id, Self::Name, Self::Active];
}

impl TsvColumn for SchemeColumn {
    const ALL: &'static [Self] = &[
        Self::Id,
        Self::Name,
        Self::Active,
        Self::Bundled,
        Self::Types,
        Self::Primary,
        Self::Secondary,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Name => "name",
            Self::Active => "active",
            Self::Bundled => "bundled",
            Self::Types => "types",
            Self::Primary => "primary",
            Self::Secondary => "secondary",
        }
    }
}

/// Single color scheme entry for `customize scheme list`.
#[derive(Debug, Clone)]
pub(crate) struct SchemeItem {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) theme: &'static str,
    pub(crate) active: bool,
    pub(crate) bundled: bool,
    pub(crate) types: Vec<String>,
    pub(crate) primary: &'static str,
    pub(crate) secondary: &'static str,
    pub(crate) selection_bg: Option<String>,
}

/// Unified non-interactive output model for `customize scheme list`.
pub(crate) struct ListOutput<'a> {
    pub(crate) items: &'a [SchemeItem],
}

/// Unified non-interactive output model for `customize scheme use|create|rename|delete`.
pub(crate) enum ActionOutput {
    Use {
        theme: &'static str,
        key: &'static str,
        id: String,
        name: String,
        previous_id: String,
    },
    Create {
        theme: &'static str,
        key: &'static str,
        id: String,
        name: String,
        cloned_from: String,
        active: bool,
        types: Vec<String>,
        primary: &'static str,
        secondary: &'static str,
    },
    Rename {
        id: String,
        name: String,
        previous_name: String,
    },
    Delete {
        id: String,
        name: String,
        reset_themes: Vec<&'static str>,
    },
}

/// Stable JSON wire specifications for `customize scheme` commands.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// One entry inside the JSON array emitted by `customize scheme list --json`.
        pub(crate) struct SchemeItem {
            id: String,
            name: String,
            theme: String,
            active: bool,
            bundled: bool,
            types: [String],
            primary: String,
            secondary: String,
            selection_bg: Option<String>,
        }

        /// Single action receipt emitted by `customize scheme use|create|rename|delete --json`.
        #[serde(tag = "action", rename_all = "snake_case")]
        pub(crate) enum SchemeAction {
            Use {
                theme: String,
                key: String,
                id: String,
                name: String,
                previous_id: String,
            },
            Create {
                theme: String,
                key: String,
                id: String,
                name: String,
                cloned_from: String,
                active: bool,
                types: [String],
                primary: String,
                secondary: String,
            },
            Rename {
                id: String,
                name: String,
                previous_name: String,
            },
            Delete {
                id: String,
                name: String,
                reset_themes: [String],
            },
        }
    }

    impl JsonOutput for SchemeItem {}
    impl JsonOutput for SchemeAction {}
}

impl ToJson for ListOutput<'_> {
    type Spec = Vec<json::SchemeItem>;

    fn to_json(&self) -> Self::Spec {
        self.items
            .iter()
            .map(|item| json::SchemeItem {
                id: item.id.clone(),
                name: item.name.clone(),
                theme: item.theme.to_owned(),
                active: item.active,
                bundled: item.bundled,
                types: item.types.clone(),
                primary: item.primary.to_owned(),
                secondary: item.secondary.to_owned(),
                selection_bg: item.selection_bg.clone(),
            })
            .collect()
    }
}

impl ToTsv for ListOutput<'_> {
    type Column = SchemeColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        tsv::write_columns_header(out, headers, columns)?;
        for item in self.items {
            let active_str = if item.active { "true" } else { "false" };
            let bundled_str = if item.bundled { "true" } else { "false" };
            let types_str = item.types.join(",");
            tsv::write_columns_row(out, columns, |col| match col {
                SchemeColumn::Id => item.id.as_str(),
                SchemeColumn::Name => item.name.as_str(),
                SchemeColumn::Active => active_str,
                SchemeColumn::Bundled => bundled_str,
                SchemeColumn::Types => types_str.as_str(),
                SchemeColumn::Primary => item.primary,
                SchemeColumn::Secondary => item.secondary,
            })?;
        }
        Ok(())
    }
}

impl ToConsole for ListOutput<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Plain => {
                for item in self.items {
                    let marker = if item.active { "*" } else { " " };
                    writeln!(
                        out,
                        "{marker} {}  {}  bundled={}  types={}  primary={}  secondary={}",
                        text(&item.id),
                        text(&item.name),
                        item.bundled,
                        item.types.join(","),
                        item.primary,
                        item.secondary,
                    )?;
                }
                Ok(())
            }
            ConsoleMode::Interactive => {
                let style = OutputStyle::new();
                for item in self.items {
                    let marker = if item.active {
                        style.success("*")
                    } else {
                        " ".to_owned()
                    };
                    let id = if item.active {
                        style.primary(text(&item.id))
                    } else {
                        style.important(text(&item.id))
                    };
                    let name = style.secondary(text(&item.name));
                    let origin = if item.bundled { "bundled" } else { "custom" };
                    let primary = paint_color(&style, item.primary);
                    let secondary = paint_color(&style, item.secondary);
                    writeln!(
                        out,
                        "{marker} {id}  {name}  {}  {}  primary={primary}  secondary={secondary}",
                        style.muted(format!("[{origin}]")),
                        style.muted(item.types.join(",")),
                    )?;
                }
                Ok(())
            }
        }
    }
}

impl ToJson for ActionOutput {
    type Spec = json::SchemeAction;

    fn to_json(&self) -> Self::Spec {
        match self {
            Self::Use {
                theme,
                key,
                id,
                name,
                previous_id,
            } => json::SchemeAction::Use {
                theme: (*theme).to_owned(),
                key: (*key).to_owned(),
                id: id.clone(),
                name: name.clone(),
                previous_id: previous_id.clone(),
            },
            Self::Create {
                theme,
                key,
                id,
                name,
                cloned_from,
                active,
                types,
                primary,
                secondary,
            } => json::SchemeAction::Create {
                theme: (*theme).to_owned(),
                key: (*key).to_owned(),
                id: id.clone(),
                name: name.clone(),
                cloned_from: cloned_from.clone(),
                active: *active,
                types: types.clone(),
                primary: (*primary).to_owned(),
                secondary: (*secondary).to_owned(),
            },
            Self::Rename {
                id,
                name,
                previous_name,
            } => json::SchemeAction::Rename {
                id: id.clone(),
                name: name.clone(),
                previous_name: previous_name.clone(),
            },
            Self::Delete {
                id,
                name,
                reset_themes,
            } => json::SchemeAction::Delete {
                id: id.clone(),
                name: name.clone(),
                reset_themes: reset_themes.iter().map(|s| (*s).to_owned()).collect(),
            },
        }
    }
}

impl ToConsole for ActionOutput {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Plain => match self {
                Self::Use {
                    theme,
                    id,
                    name,
                    previous_id,
                    ..
                } => writeln!(
                    out,
                    "use: theme={theme} id={} name={:?} previous_id={}",
                    text(id),
                    text(name),
                    text(previous_id),
                ),
                Self::Create {
                    theme,
                    id,
                    name,
                    cloned_from,
                    active,
                    ..
                } => writeln!(
                    out,
                    "create: theme={theme} id={} name={:?} cloned_from={} active={active}",
                    text(id),
                    text(name),
                    text(cloned_from),
                ),
                Self::Rename {
                    id,
                    name,
                    previous_name,
                } => writeln!(
                    out,
                    "rename: id={} name={:?} previous_name={:?}",
                    text(id),
                    text(name),
                    text(previous_name),
                ),
                Self::Delete {
                    id,
                    name,
                    reset_themes,
                } => writeln!(
                    out,
                    "delete: id={} name={:?} reset_themes={}",
                    text(id),
                    text(name),
                    reset_themes.join(","),
                ),
            },
            ConsoleMode::Interactive => {
                let style = OutputStyle::new();
                match self {
                    Self::Use {
                        theme,
                        id,
                        name,
                        previous_id,
                        ..
                    } => writeln!(
                        out,
                        "{} {} {} for {} {}",
                        style.success("Selected"),
                        style.primary(text(id)),
                        style.secondary(format!("({})", text(name))),
                        style.important(theme),
                        style.muted(format!("(was {})", text(previous_id))),
                    ),
                    Self::Create {
                        theme,
                        id,
                        name,
                        cloned_from,
                        ..
                    } => writeln!(
                        out,
                        "{} {} {} for {} {}",
                        style.success("Created"),
                        style.primary(text(id)),
                        style.secondary(format!("({})", text(name))),
                        style.important(theme),
                        style.muted(format!("(cloned from {})", text(cloned_from))),
                    ),
                    Self::Rename {
                        id,
                        name,
                        previous_name,
                    } => writeln!(
                        out,
                        "{} {}: {} -> {}",
                        style.success("Renamed"),
                        style.primary(text(id)),
                        style.muted(text(previous_name)),
                        style.secondary(text(name)),
                    ),
                    Self::Delete {
                        id,
                        name,
                        reset_themes,
                    } => {
                        if reset_themes.is_empty() {
                            writeln!(
                                out,
                                "{} {} {}",
                                style.success("Deleted"),
                                style.primary(text(id)),
                                style.muted(format!("({})", text(name))),
                            )
                        } else {
                            writeln!(
                                out,
                                "{} {} {} {}",
                                style.success("Deleted"),
                                style.primary(text(id)),
                                style.muted(format!("({})", text(name))),
                                style.warning(format!(
                                    "(reset {})",
                                    reset_themes.join(", ")
                                )),
                            )
                        }
                    }
                }
            }
        }
    }
}

fn paint_color(style: &OutputStyle, name: &str) -> String {
    match Color::parse(name) {
        Some(color) => style.paint(name, color.console()),
        None => style.secondary(name),
    }
}
