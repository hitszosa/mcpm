//! Customization command dispatch; configuration operations belong to the theme module.

use std::io::{self, Write};

use anyhow::{Context, Result};
use clap::{Args, Subcommand, ValueEnum};
use kacco_rich::rich;

use crate::display::style::{OutputStyle, text};
use crate::{
    help::{self, Help},
    terminal,
    theme::config::{self, Config},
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
            - [Console](primary) (`--no-ui` or any subcommand): run `list`, `scheme`, `get`, or `set` non-interactively.
            - [Raw](primary) (`--raw` or redirected stdout): tab-separated names and values.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(crate) struct CustomizeArgs {
    #[arg(
        short = 'N',
        long,
        help = help::inline(&rich!(
            "List effective settings instead of opening the interactive editor"
        ))
    )]
    no_ui: bool,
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
}

#[derive(Subcommand, Debug)]
enum CustomizeCommand {
    /// List effective settings, including defaults (Console, Raw).
    List,
    /// List, select, create, rename or delete color schemes (Console, Raw).
    #[command(subcommand)]
    Scheme(SchemeCommand),
    /// Read one effective setting (Console, Raw).
    Get {
        /// Setting key or display label (case-insensitive).
        key: String,
    },
    /// Validate and persist one setting (Console, Raw).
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
}

#[derive(Subcommand, Debug)]
enum SchemeCommand {
    /// List available color schemes for the selected --theme slot.
    List,
    /// Select the active color scheme for the selected --theme slot.
    Use {
        /// Color scheme identifier.
        id: String,
    },
    /// Create a new custom color scheme cloned from the selected --theme slot.
    Create {
        /// Immutable identifier for the new scheme.
        id: String,
        /// Display name; defaults to the ID.
        #[arg(long)]
        name: Option<String>,
    },
    /// Rename a custom color scheme.
    Rename {
        /// Color scheme identifier.
        id: String,
        /// New display name.
        name: String,
    },
    /// Delete a custom color scheme.
    Delete {
        /// Color scheme identifier.
        id: String,
    },
}

pub(crate) fn run(args: CustomizeArgs) -> Result<()> {
    let directory = config::directory()?;
    let mut config = crate::theme::get().config.clone();
    if args.command.is_none()
        && !args.no_ui
        && terminal::stdout_is_tty()
        && terminal::stderr_is_tty()
    {
        return tui::run(config, &directory);
    }
    let entries = match args.command.unwrap_or(CustomizeCommand::List) {
        CustomizeCommand::List => settings::fields(&config, true)
            .into_iter()
            .map(|field| (field.label, field.value))
            .collect(),
        CustomizeCommand::Scheme(command) => {
            let mut changed = true;
            match command {
                SchemeCommand::List => changed = false,
                SchemeCommand::Use { id } => config.set(args.theme.key(), &id)?,
                SchemeCommand::Create { id, name } => {
                    config.create_palette(args.theme.key(), &id)?;
                    if let Some(name) = name {
                        config.rename_palette(&id, &name)?;
                    }
                }
                SchemeCommand::Rename { id, name } => config.rename_palette(&id, &name)?,
                SchemeCommand::Delete { id } => config.delete_palette(&id)?,
            }
            if changed {
                config.save_styles(&directory)?;
            }
            config
                .choices(args.theme.key())
                .into_iter()
                .map(|id| {
                    let name = config.palette_name(&id);
                    (id, name)
                })
                .collect()
        }
        CustomizeCommand::Get { key } => {
            let key = resolve(&config, &key);
            vec![
                config
                    .entries()
                    .into_iter()
                    .find(|(name, _)| name == &key)
                    .with_context(|| format!("unknown customization key {key:?}"))?,
            ]
        }
        CustomizeCommand::Set { key, value } => {
            let key = resolve(&config, &key);
            config.set(&key, &value)?;
            config.save_key(&directory, &key)?;
            vec![(key, value)]
        }
    };
    let labels = settings::fields(&config, true);
    let entries: Vec<_> = entries
        .into_iter()
        .map(|(key, value)| {
            labels
                .iter()
                .find(|field| field.key == key)
                .map(|field| (field.label.clone(), field.value.clone()))
                .unwrap_or_else(|| {
                    if let Some((id, field)) = key
                        .strip_prefix("styles.")
                        .and_then(|rest| rest.rsplit_once('.'))
                    {
                        (
                            format!(
                                "{} {}{}",
                                config.palette_name(id),
                                settings::title(field),
                                if field == "name" { "" } else { " Color" }
                            ),
                            crate::theme::Color::parse(&value)
                                .map(|color| color.tui_name().to_owned())
                                .unwrap_or(value),
                        )
                    } else {
                        (key, value)
                    }
                })
        })
        .collect();
    let style = OutputStyle::new();
    let mut output = io::stdout().lock();
    for (key, value) in entries {
        if terminal::stdout_is_tty() {
            writeln!(
                output,
                "{} = {}",
                style.muted(text(&key)),
                style.secondary(text(&value))
            )?;
        } else {
            writeln!(output, "{}\t{}", text(&key), text(&value))?;
        }
    }
    Ok(())
}

fn resolve(config: &Config, name: &str) -> String {
    settings::fields(config, true)
        .iter()
        .find(|field| field.label.eq_ignore_ascii_case(name))
        .map(|field| field.key.clone())
        .unwrap_or_else(|| name.to_owned())
}
