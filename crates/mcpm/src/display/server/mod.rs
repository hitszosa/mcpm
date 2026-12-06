//! Console and Raw presentation for server output.

pub(crate) mod attach;
pub(crate) mod control;
pub(crate) mod exec;
pub(crate) mod launch;
pub(crate) mod loader;
pub(crate) mod log;
pub(crate) mod logs;
pub(crate) mod status;
pub(crate) mod text;

use kacco_rich::rich;
use std::io::{self, Write};

use crate::{
    display::{
        console::ConsoleWriter,
        rich::line,
        style::{OutputStyle, text},
        workspace::{
            full_command, truncate_command, write_remote_console_header, write_remote_tsv_prefix,
        },
    },
    server::RemoteInfo,
    terminal,
};
pub(crate) use crate::display::workspace::format_exit;
use kacco::operations::server::info::{RconInfo, ServerInfo, ServerLoaderInfo};

pub(crate) fn write_snapshot(
    output: &mut impl Write,
    server: &ServerInfo,
    show_full_command: bool,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    let loader = &server.loader;
    let style = OutputStyle::new();
    let name = text(&server.name);
    let path = text(&server.path);
    let version = text(&server.minecraft_version);
    let command = server
        .start
        .as_ref()
        .map(full_command)
        .unwrap_or_else(|| "unavailable".into());
    let (loader_name, loader_version) = match loader {
        ServerLoaderInfo::Known(info) => (text(&info.name), text(&info.version)),
        ServerLoaderInfo::Vanilla => ("Vanilla".into(), String::new()),
        ServerLoaderInfo::Unrecognized => ("Unrecognized".into(), String::new()),
    };
    if !terminal::stdout_is_tty() {
        if let Some(remote) = remote {
            write_remote_tsv_prefix(output, remote)?;
        }
        let loader_label = match loader {
            ServerLoaderInfo::Vanilla => "vanilla",
            ServerLoaderInfo::Unrecognized => "unrecognized",
            ServerLoaderInfo::Known(info) => &info.name,
        };
        return writeln!(
            output,
            "{name}\t{path}\t{version}\t{}\t{loader_version}\t{command}",
            text(loader_label)
        );
    }
    let mut output = ConsoleWriter::new(output);
    if let Some(remote) = remote {
        write_remote_console_header(&mut output, remote, &style)?;
    }
    writeln!(
        output,
        "{} {} {}",
        style.primary(name),
        style.normal("at"),
        style.muted(path)
    )?;
    let loader_name = match loader {
        ServerLoaderInfo::Known(info) => style.loader(info.kind.as_str(), &loader_name),
        ServerLoaderInfo::Vanilla => style.loader("vanilla", &loader_name),
        ServerLoaderInfo::Unrecognized => style.muted(loader_name),
    };
    write!(output, "{} {}", style.secondary(version), loader_name)?;
    if matches!(loader, ServerLoaderInfo::Known(_)) {
        write!(output, " {}", style.secondary(loader_version))?;
    }
    writeln!(output)?;
    match server.rcon.as_ref().unwrap_or(&RconInfo::Disabled) {
        RconInfo::Disabled => writeln!(
            output,
            "{}",
            line(&rich!("RCON: [disabled](muted)"), &style)
        )?,
        RconInfo::Enabled {
            port,
            masked_password,
        } => {
            writeln!(output, "{}", line(&rich!("RCON: `{port}`"), &style))?;
            writeln!(
                output,
                "{}",
                line(&rich!("RCON password: [{masked_password}](muted)"), &style)
            )?;
        }
        RconInfo::ParseFailed => writeln!(
            output,
            "{}",
            line(&rich!("RCON: [parse failed](warning)"), &style)
        )?,
        RconInfo::PropertiesParseFailed => writeln!(
            output,
            "{}",
            line(&rich!("[parse failed](warning)"), &style)
        )?,
    }
    writeln!(output)?;
    write!(
        output,
        "{}",
        style.muted(format_args!("metadata version {}", server.metadata_version))
    )?;
    if let Some(configuration) = &server.configuration {
        for (label, present) in [
            ("launch.toml", configuration.launch),
            ("conf.toml", configuration.conf),
        ] {
            let status = format!("{label} {}", if present { "configured" } else { "missing" });
            let content = if present {
                rich!("[{status}](muted)")
            } else {
                rich!("[{status}](warning)")
            };
            write!(output, " {} {}", style.muted("·"), line(&content, &style))?;
        }
    }
    writeln!(output)?;
    if server.start.is_some() || show_full_command {
        let command = if show_full_command {
            command
        } else {
            truncate_command(&command, textwrap::termwidth().saturating_sub(16))
        };
        writeln!(
            output,
            "{}{}",
            style.muted("Start command: "),
            style.muted(command)
        )?;
    }
    Ok(())
}
