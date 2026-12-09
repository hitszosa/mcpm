//! Output contracts for `customize` commands (`TUI`, `Console`, `TSV`, and `JSON`).

use clap::ValueEnum;

use crate::{
    display::style::{OutputStyle, text},
    output::{ModeSpec, TsvColumn},
    theme::Color,
};

// Modules

pub(crate) mod get;
pub(crate) mod list;
pub(crate) mod scheme;
pub(crate) mod set;

/// Supported output modes for bare `customize` (`TUI` on TTY, `TSV` on non-TTY, explicit `Console`/`JSON`).
pub(crate) const ROOT_MODE: ModeSpec = ModeSpec::tui_table();

/// Selectable TSV columns for `customize` and `customize list`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum SettingColumn {
    Key,
    Value,
    Label,
    Display,
}

impl SettingColumn {
    /// Default TSV columns when neither `--columns` nor `--column` is specified.
    pub(crate) const DEFAULTS: &'static [Self] = &[Self::Key, Self::Value];
}

impl TsvColumn for SettingColumn {
    const ALL: &'static [Self] = &[Self::Key, Self::Value, Self::Label, Self::Display];

    fn name(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Value => "value",
            Self::Label => "label",
            Self::Display => "display",
        }
    }
}

/// Unified customization setting entry carrying both canonical persisted `value` and human `display`.
#[derive(Debug, Clone)]
pub(crate) struct SettingEntry {
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) value: String,
    pub(crate) display: String,
}

impl SettingEntry {
    pub(crate) fn to_setting_json(&self) -> json::Setting {
        json::Setting {
            key: self.key.clone(),
            label: self.label.clone(),
            value: self.value.clone(),
            display: self.display.clone(),
        }
    }
}

/// Stable JSON wire specifications shared across `customize` setting outputs.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Single customization setting object used by `customize`, `customize list`, and `customize get`.
        pub(crate) struct Setting {
            key: String,
            label: String,
            value: String,
            display: String,
        }
    }

    impl JsonOutput for Setting {}
}

/// Paints a setting display value with its actual terminal foreground color when `raw_value`
/// parses as a valid palette color, otherwise falling back to the theme secondary role.
pub(super) fn paint_value(style: &OutputStyle, raw_value: &str, display: &str) -> String {
    let safe = text(display);
    match Color::parse(raw_value) {
        Some(color) => style.paint(safe, color.console()),
        None => style.secondary(safe),
    }
}
