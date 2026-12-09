//! Customization command dispatch; configuration operations belong to the theme module.

use std::io::{self, Write};

use anyhow::{Context, Result};
use clap::{Args, Subcommand, ValueEnum};
use kacco_rich::rich;

use crate::{
    display::style::text,
    help::{self, Help},
    output::{
        self, OutputFormat, TsvArgs,
        customize::{
            ROOT_MODE, SettingColumn, SettingEntry, get, list,
            scheme::{
                self, ActionOutput, ListOutput as SchemeListOutput, SchemeColumn, SchemeItem,
            },
            set,
        },
    },
    theme::{
        Color,
        config::{self, Config},
    },
};

mod preview;
mod settings;
mod tui;

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Configuration",
        &rich!(
            "
            - Stored in `~/.mcpm/frontend/theme`; missing values fall back to bundled defaults.
            - `NO_COLOR` disables terminal styling without preventing configuration changes.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} customize`
            - `{tools} customize list --tsv -H`
            - `{tools} customize list --json`
            - `{tools} customize get theme.console_dark --json`
            - `{tools} customize scheme list --tsv -H`
            - `{tools} customize scheme create ocean --name Ocean`
            - `{tools} customize scheme use ocean`
            - `{tools} customize scheme rename ocean 'Ocean Blue'`
            - `{tools} customize scheme delete ocean`
            - `{tools} customize set 'TUI Dark Primary Color' Cyan`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [TUI](primary) (terminal default when no subcommand is given): preview, select, create, rename, and delete color schemes.
            - [Console](primary) (`--console` or any subcommand on a terminal; also redirected default for `get`, `set`, and `scheme use|create|rename|delete`): non-interactive output.
            - [TSV](primary) (redirected default for bare `customize`, `list`, and `scheme list`, or `--tsv`): tab-separated rows; supports `-H`/`--headers` and `--columns`/`--column`.
            - [JSON](primary) (`--json`): JSON array for `customize` / `list` / `scheme list`, and JSON object for `get`, `set`, and `scheme use|create|rename|delete`.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(crate) struct CustomizeArgs {
    #[command(subcommand)]
    command: Option<CustomizeCommand>,
    #[arg(
        long,
        global = true,
        value_enum,
        default_value = "console-dark",
        help = help::inline(&rich!(
            "Color theme slot managed by `scheme` subcommands"
        ))
    )]
    theme: Category,
    #[command(flatten)]
    tsv: TsvArgs<SettingColumn>,
}

#[derive(Subcommand, Debug)]
enum CustomizeCommand {
    /// List effective settings, including defaults (Console, TSV, JSON).
    List {
        #[command(flatten)]
        tsv: TsvArgs<SettingColumn>,
    },
    /// List, select, create, rename or delete color schemes.
    #[command(subcommand)]
    Scheme(SchemeCommand),
    /// Read one effective setting (Console, JSON).
    Get {
        /// Setting key or display label (case-insensitive).
        key: String,
    },
    /// Validate and persist one setting (Console, JSON).
    Set {
        /// Setting key or display label (case-insensitive).
        key: String,
        /// New value to validate and save.
        value: String,
    },
}

#[derive(Clone, Copy, ValueEnum, Debug)]
enum Category {
    ConsoleDark,
    ConsoleLight,
    TuiDark,
    TuiLight,
}

impl Category {
    fn key(self) -> &'static str {
        match self {
            Self::TuiDark => "theme.tui_dark",
            Self::TuiLight => "theme.tui_light",
            Self::ConsoleDark => "theme.console_dark",
            Self::ConsoleLight => "theme.console_light",
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::ConsoleDark => "console-dark",
            Self::ConsoleLight => "console-light",
            Self::TuiDark => "tui-dark",
            Self::TuiLight => "tui-light",
        }
    }

    fn slot_flags(self) -> (bool, bool) {
        match self {
            Self::ConsoleDark => (false, false),
            Self::ConsoleLight => (false, true),
            Self::TuiDark => (true, false),
            Self::TuiLight => (true, true),
        }
    }
}

#[derive(Subcommand, Debug)]
enum SchemeCommand {
    /// List available color schemes for the selected --theme slot (Console, TSV, JSON).
    List {
        #[command(flatten)]
        tsv: TsvArgs<SchemeColumn>,
    },
    /// Select the active color scheme for the selected --theme slot (Console, JSON).
    Use {
        /// Color scheme identifier.
        id: String,
    },
    /// Create a new custom color scheme cloned from the selected --theme slot (Console, JSON).
    Create {
        /// Immutable identifier for the new scheme.
        id: String,
        /// Display name; defaults to the ID.
        #[arg(long)]
        name: Option<String>,
    },
    /// Rename a custom color scheme (Console, JSON).
    Rename {
        /// Color scheme identifier.
        id: String,
        /// New display name.
        name: String,
    },
    /// Delete a custom color scheme (Console, JSON).
    Delete {
        /// Color scheme identifier.
        id: String,
    },
}

pub(crate) fn run(args: CustomizeArgs) -> Result<()> {
    let format = match &args.command {
        None => output::resolve("customize", ROOT_MODE)?,
        Some(CustomizeCommand::List { .. }) => output::resolve("customize list", list::MODE)?,
        Some(CustomizeCommand::Get { .. }) => output::resolve("customize get", get::MODE)?,
        Some(CustomizeCommand::Set { .. }) => output::resolve("customize set", set::MODE)?,
        Some(CustomizeCommand::Scheme(SchemeCommand::List { .. })) => {
            output::resolve("customize scheme list", scheme::LIST_MODE)?
        }
        Some(CustomizeCommand::Scheme(SchemeCommand::Use { .. })) => {
            output::resolve("customize scheme use", scheme::ACTION_MODE)?
        }
        Some(CustomizeCommand::Scheme(SchemeCommand::Create { .. })) => {
            output::resolve("customize scheme create", scheme::ACTION_MODE)?
        }
        Some(CustomizeCommand::Scheme(SchemeCommand::Rename { .. })) => {
            output::resolve("customize scheme rename", scheme::ACTION_MODE)?
        }
        Some(CustomizeCommand::Scheme(SchemeCommand::Delete { .. })) => {
            output::resolve("customize scheme delete", scheme::ACTION_MODE)?
        }
    };

    if args.command.is_some() && (args.tsv.headers() || args.tsv.is_explicit()) {
        return Err(output::UsageError::InvalidArgument(
            "`-H`/`--headers` and `--columns`/`--column` belong on `customize`, `customize list`, or `customize scheme list` directly"
                .to_owned(),
        )
        .into());
    }

    let directory = config::directory()?;
    let mut config = crate::theme::get().config.clone();
    if format == OutputFormat::Tui {
        return tui::run(config, &directory);
    }

    let mut stdout = io::stdout().lock();
    match args.command {
        None => {
            let entries = list_entries(&config);
            let columns = args.tsv.selected(SettingColumn::DEFAULTS);
            let out = list::Output { entries: &entries };
            output::render_table(&mut stdout, &out, format, &columns, args.tsv.headers())?;
        }
        Some(CustomizeCommand::List { tsv }) => {
            let entries = list_entries(&config);
            let columns = tsv.selected(SettingColumn::DEFAULTS);
            let out = list::Output { entries: &entries };
            output::render_table(&mut stdout, &out, format, &columns, tsv.headers())?;
        }
        Some(CustomizeCommand::Get { key }) => {
            let key = resolve(&config, &key);
            let raw_value = raw_entry(&config, &key)
                .with_context(|| format!("unknown customization key {key:?}"))?;
            let entry = format_entry(&config, key, raw_value);
            let out = get::Output { entry: &entry };
            output::render_console_json(&mut stdout, &out, format)?;
        }
        Some(CustomizeCommand::Set { key, value }) => {
            let key = resolve(&config, &key);
            let previous_value = raw_entry(&config, &key);
            config.set(&key, &value)?;
            config.save_key(&directory, &key)?;
            let persisted = raw_entry(&config, &key).unwrap_or(value);
            let entry = format_entry(&config, key, persisted);
            let out = set::Output {
                entry: &entry,
                previous_value: previous_value.as_deref(),
            };
            output::render_console_json(&mut stdout, &out, format)?;
        }
        Some(CustomizeCommand::Scheme(SchemeCommand::List { tsv })) => {
            let items = build_scheme_items(&config, args.theme);
            let columns = tsv.selected(SchemeColumn::DEFAULTS);
            let out = SchemeListOutput { items: &items };
            output::render_table(&mut stdout, &out, format, &columns, tsv.headers())?;
        }
        Some(CustomizeCommand::Scheme(SchemeCommand::Use { id })) => {
            let previous_id = settings::selected_id(&config, args.theme.key());
            config.set(args.theme.key(), &id)?;
            config.save_styles(&directory)?;
            let name = config.palette_name(&id);
            let out = ActionOutput::Use {
                theme: args.theme.as_str(),
                key: args.theme.key(),
                id,
                name,
                previous_id,
            };
            output::render_console_json(&mut stdout, &out, format)?;
        }
        Some(CustomizeCommand::Scheme(SchemeCommand::Create { id, name })) => {
            let cloned_from = settings::selected_id(&config, args.theme.key());
            config.create_palette(args.theme.key(), &id)?;
            if let Some(name) = name {
                config.rename_palette(&id, &name)?;
            }
            config.save_styles(&directory)?;
            let active = settings::selected_id(&config, args.theme.key()) == id;
            let out = ActionOutput::Create {
                theme: args.theme.as_str(),
                key: args.theme.key(),
                name: config.palette_name(&id),
                types: config.palette_types(&id).to_vec(),
                primary: config.palette_primary(&id).tui_name(),
                secondary: config.palette_secondary(&id).tui_name(),
                id,
                cloned_from,
                active,
            };
            output::render_console_json(&mut stdout, &out, format)?;
        }
        Some(CustomizeCommand::Scheme(SchemeCommand::Rename { id, name })) => {
            let previous_name = if scheme_exists(&config, &id) {
                config.palette_name(&id)
            } else {
                String::new()
            };
            config.rename_palette(&id, &name)?;
            config.save_styles(&directory)?;
            let resolved_name = config.palette_name(&id);
            let out = ActionOutput::Rename {
                id,
                name: resolved_name,
                previous_name,
            };
            output::render_console_json(&mut stdout, &out, format)?;
        }
        Some(CustomizeCommand::Scheme(SchemeCommand::Delete { id })) => {
            let name = if scheme_exists(&config, &id) {
                config.palette_name(&id)
            } else {
                String::new()
            };
            let before_selected = config.selected_palettes();
            config.delete_palette(&id)?;
            config.save_styles(&directory)?;
            const SLOTS: [&str; 4] = ["console-dark", "console-light", "tui-dark", "tui-light"];
            let reset_themes = before_selected
                .iter()
                .enumerate()
                .filter(|(_, selected)| *selected == &id)
                .map(|(index, _)| SLOTS[index])
                .collect();
            let out = ActionOutput::Delete {
                id,
                name,
                reset_themes,
            };
            output::render_console_json(&mut stdout, &out, format)?;
        }
    }
    stdout.flush()?;
    Ok(())
}

fn list_entries(config: &Config) -> Vec<SettingEntry> {
    settings::fields(config, true)
        .into_iter()
        .map(settings::Field::into_entry)
        .collect()
}

fn build_scheme_items(config: &Config, category: Category) -> Vec<SchemeItem> {
    let defaults = Config::defaults();
    let active = settings::selected_id(config, category.key());
    let (is_tui, is_light) = category.slot_flags();
    config
        .choices(category.key())
        .into_iter()
        .map(|id| {
            let is_active = id == active;
            let selection_bg = if is_active {
                config.palette_for(is_tui, is_light).selection_bg
            } else {
                let mut probe = config.clone();
                if probe.set(category.key(), &id).is_ok() {
                    probe.palette_for(is_tui, is_light).selection_bg
                } else {
                    None
                }
            }
            .map(|rgb| format!("#{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b));
            SchemeItem {
                name: config.palette_name(&id),
                theme: category.as_str(),
                active: is_active,
                bundled: scheme_exists(&defaults, &id),
                types: config.palette_types(&id).to_vec(),
                primary: config.palette_primary(&id).tui_name(),
                secondary: config.palette_secondary(&id).tui_name(),
                selection_bg,
                id,
            }
        })
        .collect()
}

fn scheme_exists(config: &Config, id: &str) -> bool {
    config.choices("theme.console_dark").iter().any(|c| c == id)
        || config.choices("theme.tui_dark").iter().any(|c| c == id)
}

fn raw_entry(config: &Config, key: &str) -> Option<String> {
    if let Some((_, value)) = config.entries().into_iter().find(|(name, _)| name == key) {
        return Some(value);
    }
    let (id, field) = key.strip_prefix("styles.")?.rsplit_once('.')?;
    if !scheme_exists(config, id) {
        return None;
    }
    match field {
        "name" => Some(config.palette_name(id)),
        "types" => Some(config.palette_types(id).join(",")),
        "primary" => Some(config.palette_primary(id).tui_name().to_owned()),
        "secondary" => Some(config.palette_secondary(id).tui_name().to_owned()),
        "important" | "normal" | "muted" | "warning" | "success" | "danger" | "selection_bg" => {
            let types = config.palette_types(id);
            let (slot_key, is_tui) = if types.iter().any(|t| t == "console") {
                ("theme.console_dark", false)
            } else {
                ("theme.tui_dark", true)
            };
            let mut probe = config.clone();
            probe.set(slot_key, id).ok()?;
            let palette = probe.palette_for(is_tui, false);
            match field {
                "important" => Some(palette.important.tui_name().to_owned()),
                "normal" => Some(palette.normal.tui_name().to_owned()),
                "muted" => Some(palette.muted.tui_name().to_owned()),
                "warning" => Some(palette.warning.tui_name().to_owned()),
                "success" => Some(palette.success.tui_name().to_owned()),
                "danger" => Some(palette.danger.tui_name().to_owned()),
                "selection_bg" => palette
                    .selection_bg
                    .map(|rgb| format!("#{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b)),
                _ => None,
            }
        }
        _ => None,
    }
}

fn format_entry(config: &Config, key: String, value: String) -> SettingEntry {
    if let Some(field) = settings::fields(config, true)
        .into_iter()
        .find(|field| field.key == key)
    {
        return field.into_entry();
    }
    if let Some((id, field)) = key
        .strip_prefix("styles.")
        .and_then(|rest| rest.rsplit_once('.'))
    {
        let label = format!(
            "{} {}{}",
            config.palette_name(id),
            settings::title(field),
            if matches!(field, "name" | "types" | "selection_bg") {
                ""
            } else {
                " Color"
            }
        );
        let display = Color::parse(&value)
            .map(|color| color.tui_name().to_owned())
            .unwrap_or_else(|| value.clone());
        SettingEntry {
            key,
            label,
            value,
            display,
        }
    } else {
        let display = Color::parse(&value)
            .map(|color| color.tui_name().to_owned())
            .unwrap_or_else(|| value.clone());
        SettingEntry {
            label: key.clone(),
            key,
            value,
            display,
        }
    }
}

fn resolve(config: &Config, name: &str) -> String {
    settings::fields(config, true)
        .iter()
        .find(|field| field.label.eq_ignore_ascii_case(name))
        .map(|field| field.key.clone())
        .unwrap_or_else(|| name.to_owned())
}
