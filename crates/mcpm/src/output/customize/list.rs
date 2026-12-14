//! Output contract for `customize` (non-TUI) and `customize list` (`Console`, `TSV`, and `JSON`).

use std::io::{self, Write};

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson, ToTsv, tsv},
};

use super::{SettingColumn, SettingEntry, json, paint_value};

/// Supported output modes for `customize list` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Unified non-interactive output model for `customize` and `customize list`.
pub(crate) struct Output<'a> {
    pub(crate) entries: &'a [SettingEntry],
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::Setting>;

    fn to_json(&self) -> Self::Spec {
        self.entries
            .iter()
            .map(SettingEntry::to_setting_json)
            .collect()
    }
}

impl ToTsv for Output<'_> {
    type Column = SettingColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        tsv::write_columns_header(out, headers, columns)?;
        for entry in self.entries {
            tsv::write_columns_row(out, columns, |col| match col {
                SettingColumn::Key => entry.key.as_str(),
                SettingColumn::Value => entry.value.as_str(),
                SettingColumn::Label => entry.label.as_str(),
                SettingColumn::Display => entry.display.as_str(),
            })?;
        }
        Ok(())
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Plain => {
                for entry in self.entries {
                    if entry.value == entry.display {
                        writeln!(out, "{} = {}", text(&entry.key), text(&entry.value))?;
                    } else {
                        writeln!(
                            out,
                            "{} = {} ({})",
                            text(&entry.key),
                            text(&entry.value),
                            text(&entry.display)
                        )?;
                    }
                }
                Ok(())
            }
            ConsoleMode::Interactive => {
                let style = OutputStyle::new();
                let mut console = ConsoleWriter::new(out);
                let sections = [
                    ("Themes", "theme."),
                    ("Active Scheme Colors", "styles."),
                    ("Loader Colors", "loader_colors."),
                ];
                let mut wrote_section = false;
                for (heading, prefix) in sections {
                    let matching: Vec<&SettingEntry> = self
                        .entries
                        .iter()
                        .filter(|entry| entry.key.starts_with(prefix))
                        .collect();
                    if matching.is_empty() {
                        continue;
                    }
                    if wrote_section {
                        writeln!(console)?;
                    }
                    wrote_section = true;
                    writeln!(console, "{}", style.primary(heading))?;
                    let mut group = console.subwriter();
                    for entry in matching {
                        write_interactive_entry(&mut group, &style, entry)?;
                    }
                }
                let others: Vec<&SettingEntry> = self
                    .entries
                    .iter()
                    .filter(|entry| {
                        !sections
                            .iter()
                            .any(|(_, prefix)| entry.key.starts_with(prefix))
                    })
                    .collect();
                if !others.is_empty() {
                    if wrote_section {
                        writeln!(console)?;
                    }
                    writeln!(console, "{}", style.primary("Other Settings"))?;
                    let mut group = console.subwriter();
                    for entry in others {
                        write_interactive_entry(&mut group, &style, entry)?;
                    }
                }
                Ok(())
            }
        }
    }
}

fn write_interactive_entry(
    out: &mut impl Write,
    style: &OutputStyle,
    entry: &SettingEntry,
) -> io::Result<()> {
    let painted = paint_value(style, &entry.value, &entry.display);
    if entry.value == entry.display {
        writeln!(
            out,
            "{} {} = {}",
            style.normal(text(&entry.label)),
            style.muted(format!("({})", text(&entry.key))),
            painted,
        )
    } else {
        writeln!(
            out,
            "{} {} = {} {}",
            style.normal(text(&entry.label)),
            style.muted(format!("({})", text(&entry.key))),
            painted,
            style.muted(format!("[{}]", text(&entry.value))),
        )
    }
}
