//! Console rendering (`Interactive` and `Plain`) for all `mcpm [node] config` subcommands.

// Imports

use std::io::{self, Write};

use kacco::{
    operations::config::{
        ChangeOp, ChangeRecord, MutateOutput, PathOutput, ShowSectionEntry, ShowSectionKind,
        ValueType,
    },
    workspace::HostDomain,
};
use serde_json::Value as JsonValue;
use unicode_width::UnicodeWidthStr;

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{ConsoleMode, ToConsole},
};

use super::{Get, Mutate, Path, Schema, Show, Validate};

impl ToConsole for Show<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        if self.raw_file {
            if let Some(raw) = &self.output.raw {
                out.write_all(raw.as_bytes())?;
            }
            return Ok(());
        }

        if let Some(remote) = self.remote {
            remote.to_console(out, mode)?;
        }

        let style = mode.style();
        let mut writer = ConsoleWriter::new(out);

        writeln!(
            writer,
            "{} {} {}",
            style.primary(text(&self.output.filename)),
            style.normal("at"),
            style.muted(text(&self.output.file.to_string_lossy())),
        )?;

        let mut body = writer.subwriter();
        for section in &self.output.sections {
            match section.kind {
                ShowSectionKind::Root => {
                    for entry in &section.entries {
                        write_section_entry(&mut body, entry, &style)?;
                    }
                }
                ShowSectionKind::Table => {
                    if let Some(header) = &section.header {
                        writeln!(
                            body,
                            "{}",
                            style.secondary(format_args!("[{}]", text(header)))
                        )?;
                    }
                    let mut sub = body.subwriter();
                    for entry in &section.entries {
                        write_section_entry(&mut sub, entry, &style)?;
                    }
                }
                ShowSectionKind::ArrayOfTables => {
                    if let Some(header) = &section.header {
                        writeln!(
                            body,
                            "{}",
                            style.secondary(format_args!("[[{}]]", text(header)))
                        )?;
                    }
                    let mut sub = body.subwriter();
                    for entry in &section.entries {
                        write_section_entry(&mut sub, entry, &style)?;
                    }
                }
            }
        }
        Ok(())
    }
}

impl ToConsole for Get<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut writer = ConsoleWriter::new(out);
        for entry in &self.output.entries {
            match entry.value_type {
                ValueType::Table => {
                    writeln!(
                        writer,
                        "{}{}",
                        style.important(text(&entry.key)),
                        style.muted(":")
                    )?;
                    let mut sub = writer.subwriter();
                    write_nested_json(&mut sub, &entry.value, &style)?;
                }
                ValueType::ArrayOfTables => {
                    writeln!(
                        writer,
                        "{}{}",
                        style.important(text(&entry.key)),
                        style.muted(":")
                    )?;
                    let mut sub = writer.subwriter();
                    if let JsonValue::Array(items) = &entry.value {
                        for item in items {
                            writeln!(sub, "{}", style.secondary("-"))?;
                            let mut item_writer = sub.subwriter();
                            write_nested_json(&mut item_writer, item, &style)?;
                        }
                    } else {
                        write_nested_json(&mut sub, &entry.value, &style)?;
                    }
                }
                _ => {
                    let formatted = entry.value.to_string();
                    write!(
                        writer,
                        "{} {} {}",
                        style.normal(text(&entry.key)),
                        style.muted("="),
                        style.normal(text(&formatted)),
                    )?;
                    if entry.default_used {
                        write!(writer, " {}", style.muted("(default)"))?;
                    }
                    writeln!(writer)?;
                }
            }
        }
        Ok(())
    }
}

impl ToConsole for Mutate<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut writer = ConsoleWriter::new(out);
        let filename = style.primary(text(&self.output.filename));
        let at = style.normal("at");
        let path = style.muted(text(&self.output.file.to_string_lossy()));

        if self.output.dry_run {
            let tag = style.warning("[dry-run]");
            let verb = if self.output.created {
                style.secondary("Would create")
            } else if self.output.changed {
                style.secondary("Would update")
            } else {
                style.muted("No changes to")
            };
            writeln!(writer, "{tag} {verb} {filename} {at} {path}")?;
        } else {
            let verb = if self.output.created {
                style.success("Created")
            } else if self.output.changed {
                style.success("Updated")
            } else {
                style.muted("No changes to")
            };
            writeln!(writer, "{verb} {filename} {at} {path}")?;
        }

        let mut body = writer.subwriter();
        for change in &self.output.changes {
            write_change_record(&mut body, change, &style)?;
        }
        Ok(())
    }
}

/// Emits Console-only running-instance notes and safety warnings to `stderr`.
pub(crate) fn write_mutate_notices(stderr: &mut impl Write, output: &MutateOutput) -> io::Result<()> {
    if !output.running && output.warnings.is_empty() {
        return Ok(());
    }
    let style = OutputStyle::stderr();
    let mut writer = ConsoleWriter::new(stderr);
    if output.running && !output.dry_run && (output.changed || output.created) {
        let note = match output.domain {
            HostDomain::Node => {
                "Velocity node is currently running; run `reload` or restart it for changes to take effect."
            }
            HostDomain::Server => {
                "Minecraft server is currently running; restart it (or reload if supported) for changes to take effect."
            }
        };
        writeln!(writer, "{} {}", style.secondary("note:"), style.normal(note))?;
    }
    for warning in &output.warnings {
        writeln!(
            writer,
            "{} {}",
            style.warning("warning:"),
            style.normal(text(warning))
        )?;
    }
    Ok(())
}

impl ToConsole for Validate<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let mut writer = ConsoleWriter::new(out);
        if mode == ConsoleMode::Plain {
            for file in &self.output.files {
                let filename = text(&file.filename);
                let path = file
                    .file
                    .as_ref()
                    .map(|path| text(&path.to_string_lossy()));
                let suffix = path.as_deref().map_or(String::new(), |p| format!("  {p}"));
                if file.valid && file.exists == Some(true) {
                    writeln!(writer, "[OK] {filename}{suffix}")?;
                } else if file.valid {
                    writeln!(writer, "[MISSING] {filename}{suffix}")?;
                } else {
                    writeln!(writer, "[INVALID] {filename}{suffix}")?;
                    let mut sub = writer.subwriter();
                    for error in &file.errors {
                        writeln!(sub, "- {}", text(error))?;
                    }
                }
            }
            return Ok(());
        }

        let style = OutputStyle::new();
        let name_width = self
            .output
            .files
            .iter()
            .map(|file| text(&file.filename).width())
            .max()
            .unwrap_or(0);

        for file in &self.output.files {
            let filename = text(&file.filename);
            let pad = " ".repeat(name_width.saturating_sub(filename.width()) + 2);
            let path = file
                .file
                .as_ref()
                .map(|path| style.muted(text(&path.to_string_lossy())));

            if file.valid && file.exists == Some(true) {
                let suffix = path.as_deref().map_or(String::new(), |p| format!("    {p}"));
                writeln!(
                    writer,
                    "{} {}{pad}{}{suffix}",
                    style.success("✓"),
                    style.normal(&filename),
                    style.success("valid"),
                )?;
            } else if file.valid {
                let suffix = path.as_deref().map_or(String::new(), |p| format!("  {p}"));
                writeln!(
                    writer,
                    "{} {}{pad}{}{suffix}",
                    style.muted("-"),
                    style.muted(&filename),
                    style.muted("missing"),
                )?;
            } else {
                let suffix = path.as_deref().map_or(String::new(), |p| format!("  {p}"));
                writeln!(
                    writer,
                    "{} {}{pad}{}{suffix}",
                    style.danger("✗"),
                    style.important(&filename),
                    style.danger("invalid"),
                )?;
                let mut l1 = writer.subwriter();
                let mut l2 = l1.subwriter();
                for error in &file.errors {
                    writeln!(l2, "{}", style.danger(text(error)))?;
                }
            }
        }
        Ok(())
    }
}

impl ToConsole for Schema<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let mut writer = ConsoleWriter::new(out);
        let kind = if self.output.strict {
            "strict"
        } else {
            "dynamic"
        };
        writeln!(
            writer,
            "{} {} {}",
            style.normal("Schema for"),
            style.primary(text(&self.output.filename)),
            style.muted(format_args!("({kind})")),
        )?;

        let mut body = writer.subwriter();
        if self.output.fields.is_empty() {
            let message = if self.output.strict {
                "No schema fields matched the given prefix."
            } else {
                "Dynamic schema: any valid key is accepted by this file."
            };
            writeln!(body, "{}", style.muted(message))?;
            return Ok(());
        }

        for field in &self.output.fields {
            let type_label = match &field.enum_values {
                Some(values) if !values.is_empty() => {
                    format!("{}({})", field.field_type, values.join("|"))
                }
                _ => field.field_type.clone(),
            };
            let badge = if field.read_only {
                style.muted("[read-only]")
            } else if field.required {
                style.warning("[required]")
            } else if let Some(req_variants) = &field.required_for
                && !req_variants.is_empty()
            {
                style.warning(format_args!(
                    "[required: {}]",
                    text(&req_variants.join("|"))
                ))
            } else {
                style.muted("[optional]")
            };
            write!(
                body,
                "{}  {}  {badge}",
                style.important(text(&field.path)),
                style.secondary(text(&type_label)),
            )?;

            if let Some(variants) = &field.available_for
                && !variants.is_empty()
            {
                write!(
                    body,
                    "  {}",
                    style.muted(format_args!("[Available {}]", text(&variants.join("|"))))
                )?;
            }

            let mut shortcuts = Vec::new();
            if let Some(shortcut) = &field.shortcut {
                shortcuts.push(text(shortcut));
            }
            if let Some(short) = field.shortcut_short {
                shortcuts.push(text(&short.to_string()));
            }
            if !shortcuts.is_empty() {
                write!(
                    body,
                    "  {}",
                    style.muted(format_args!("({})", shortcuts.join(", ")))
                )?;
            }
            writeln!(body)?;

            if !field.description.is_empty() {
                let mut desc = body.subwriter();
                writeln!(desc, "{}", style.muted(text(&field.description)))?;
            }
        }
        Ok(())
    }
}

impl ToConsole for Path<'_> {
    fn to_console(&self, out: &mut impl Write, _mode: ConsoleMode) -> io::Result<()> {
        writeln!(out, "{}", self.output.file.to_string_lossy())
    }
}

/// Emits a Console-only missing-file note to `stderr` when the resolved config file does not yet exist.
pub(crate) fn write_path_notices(stderr: &mut impl Write, output: &PathOutput) -> io::Result<()> {
    if output.exists {
        return Ok(());
    }
    let style = OutputStyle::stderr();
    let mut writer = ConsoleWriter::new(stderr);
    writeln!(
        writer,
        "{} {}",
        style.secondary("note:"),
        style.normal("configuration file does not exist yet"),
    )
}

fn write_section_entry(
    writer: &mut ConsoleWriter<'_>,
    entry: &ShowSectionEntry,
    style: &OutputStyle,
) -> io::Result<()> {
    let key = style.normal(text(&entry.display_key));
    let eq = style.muted("=");
    let value = if entry.redacted {
        style.warning("<redacted>")
    } else {
        style.normal(text(&entry.formatted_value))
    };
    writeln!(writer, "{key} {eq} {value}")
}

fn write_change_record(
    writer: &mut ConsoleWriter<'_>,
    change: &ChangeRecord,
    style: &OutputStyle,
) -> io::Result<()> {
    let key = style.normal(text(&change.key));
    match (change.op, &change.before, &change.after) {
        (ChangeOp::Set, Some(before), Some(after)) => writeln!(
            writer,
            "{} {}{} {} {} {}",
            style.secondary("~"),
            key,
            style.muted(":"),
            format_change_value(before, change.redacted, style),
            style.muted("->"),
            format_change_value(after, change.redacted, style),
        ),
        (ChangeOp::Set, None, Some(after)) => writeln!(
            writer,
            "{} {} {} {}",
            style.success("+"),
            key,
            style.muted("="),
            format_change_value(after, change.redacted, style),
        ),
        (ChangeOp::Set, Some(before), None) => writeln!(
            writer,
            "{} {}{} {} {} {}",
            style.secondary("~"),
            key,
            style.muted(":"),
            format_change_value(before, change.redacted, style),
            style.muted("->"),
            style.muted("null"),
        ),
        (ChangeOp::Set, None, None) => writeln!(writer, "{} {key}", style.secondary("~")),
        (ChangeOp::Unset, Some(before), _) => writeln!(
            writer,
            "{} {} {}{}{}",
            style.danger("-"),
            key,
            style.muted("(was "),
            format_change_value(before, change.redacted, style),
            style.muted(")"),
        ),
        (ChangeOp::Unset, None, _) => writeln!(writer, "{} {key}", style.danger("-")),
    }
}

fn format_change_value(value: &JsonValue, redacted: bool, style: &OutputStyle) -> String {
    if redacted {
        return style.warning("<redacted>");
    }
    style.normal(text(&value.to_string()))
}

fn write_nested_json(
    writer: &mut ConsoleWriter<'_>,
    value: &JsonValue,
    style: &OutputStyle,
) -> io::Result<()> {
    match value {
        JsonValue::Object(map) => {
            if map.is_empty() {
                writeln!(writer, "{}", style.muted("{}"))?;
                return Ok(());
            }
            for (k, v) in map {
                match v {
                    JsonValue::Object(_) => {
                        writeln!(writer, "{}{}", style.secondary(text(k)), style.muted(":"))?;
                        let mut sub = writer.subwriter();
                        write_nested_json(&mut sub, v, style)?;
                    }
                    _ => {
                        writeln!(
                            writer,
                            "{} {} {}",
                            style.normal(text(k)),
                            style.muted("="),
                            style.normal(text(&v.to_string())),
                        )?;
                    }
                }
            }
            Ok(())
        }
        other => writeln!(writer, "{}", style.normal(text(&other.to_string()))),
    }
}
