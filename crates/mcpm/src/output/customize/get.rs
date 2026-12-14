//! Output contract for `customize get` (`Console` and `JSON`).

use std::io::{self, Write};

use crate::{
    display::style::{OutputStyle, text},
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

use super::{SettingEntry, json, paint_value};

/// Supported output modes for `customize get` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `customize get`.
pub(crate) struct Output<'a> {
    pub(crate) entry: &'a SettingEntry,
}

impl ToJson for Output<'_> {
    type Spec = json::Setting;

    fn to_json(&self) -> Self::Spec {
        self.entry.to_setting_json()
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Plain => {
                writeln!(out, "key: {}", text(&self.entry.key))?;
                writeln!(out, "label: {}", text(&self.entry.label))?;
                writeln!(out, "value: {}", text(&self.entry.value))?;
                writeln!(out, "display: {}", text(&self.entry.display))?;
                Ok(())
            }
            ConsoleMode::Interactive => {
                let style = OutputStyle::new();
                let painted = paint_value(&style, &self.entry.value, &self.entry.display);
                if self.entry.value == self.entry.display {
                    writeln!(
                        out,
                        "{} {} = {}",
                        style.important(text(&self.entry.label)),
                        style.muted(format!("({})", text(&self.entry.key))),
                        painted,
                    )
                } else {
                    writeln!(
                        out,
                        "{} {} = {} {}",
                        style.important(text(&self.entry.label)),
                        style.muted(format!("({})", text(&self.entry.key))),
                        painted,
                        style.muted(format!("[{}]", text(&self.entry.value))),
                    )
                }
            }
        }
    }
}
