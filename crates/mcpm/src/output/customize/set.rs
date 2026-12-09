//! Output contract for `customize set` (`Console` and `JSON`).

use std::io::{self, Write};

use crate::{
    display::style::{OutputStyle, text},
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

use super::{SettingEntry, paint_value};

/// Supported output modes for `customize set` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `customize set`.
pub(crate) struct Output<'a> {
    pub(crate) entry: &'a SettingEntry,
    pub(crate) previous_value: Option<&'a str>,
}

/// Stable JSON wire specifications for `customize set --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `customize set --json`.
        pub(crate) struct Set {
            key: String,
            label: String,
            value: String,
            display: String,
            previous_value: Option<String>,
        }
    }

    impl JsonOutput for Set {}
}

impl ToJson for Output<'_> {
    type Spec = json::Set;

    fn to_json(&self) -> Self::Spec {
        json::Set {
            key: self.entry.key.clone(),
            label: self.entry.label.clone(),
            value: self.entry.value.clone(),
            display: self.entry.display.clone(),
            previous_value: self.previous_value.map(str::to_owned),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Plain => match self.previous_value {
                Some(previous) => writeln!(
                    out,
                    "updated {}: {} -> {}",
                    text(&self.entry.key),
                    text(previous),
                    text(&self.entry.value)
                ),
                None => writeln!(
                    out,
                    "set {} = {}",
                    text(&self.entry.key),
                    text(&self.entry.value)
                ),
            },
            ConsoleMode::Interactive => {
                let style = OutputStyle::new();
                let painted = paint_value(&style, &self.entry.value, &self.entry.display);
                let suffix = if self.entry.value == self.entry.display {
                    String::new()
                } else {
                    format!(" {}", style.muted(format!("[{}]", text(&self.entry.value))))
                };
                match self.previous_value {
                    Some(previous) => writeln!(
                        out,
                        "{} {} {}: {} -> {}{}",
                        style.success("Updated"),
                        style.important(text(&self.entry.label)),
                        style.muted(format!("({})", text(&self.entry.key))),
                        style.muted(text(previous)),
                        painted,
                        suffix,
                    ),
                    None => writeln!(
                        out,
                        "{} {} {} = {}{}",
                        style.success("Set"),
                        style.important(text(&self.entry.label)),
                        style.muted(format!("({})", text(&self.entry.key))),
                        painted,
                        suffix,
                    ),
                }
            }
        }
    }
}
