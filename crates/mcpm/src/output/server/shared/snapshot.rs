//! Stable JSON specs and Console (`Interactive` and `Plain`) snapshot renderers for Minecraft
//! Server metadata (`new`, `init`, `add-loader`, `info`).

use std::io::{self, Write};

use kacco::operations::server::info::{RconInfo, ServerInfo, ServerLoaderInfo};
use kacco_rich::rich;

use crate::{
    display::{
        console::ConsoleWriter,
        rich::line,
        style::{OutputStyle, text},
    },
    output::{
        ConsoleMode, ToConsole,
        json::ToJson,
        shared::workspace::{full_command, truncate_command},
    },
    server::RemoteInfo,
};

/// Stable JSON wire specifications for Minecraft Server metadata snapshots.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, shared::workspace};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        pub(crate) struct ServerSnapshot {
            name: String,
            path: String,
            minecraft_version: String,
            metadata_version: u32,
            loader: {
                state: #[serde(rename_all = "snake_case")] enum {
                    Vanilla,
                    Unrecognized,
                    Known,
                },
                kind: Option<String>,
                name: Option<String>,
                version: Option<String>,
            },
            configuration: Option<{
                launch: bool,
                conf: bool,
            }>,
            rcon: {
                status: #[serde(rename_all = "snake_case")] enum {
                    Disabled,
                    Enabled,
                    ParseFailed,
                    PropertiesParseFailed,
                },
                port: Option<u16>,
                masked_password: Option<String>,
            },
            start: Option<workspace::json::StartCommand>,
        }
    }

    impl JsonOutput for ServerSnapshot {}
}

impl ToJson for ServerInfo {
    type Spec = json::ServerSnapshot;

    fn to_json(&self) -> Self::Spec {
        use json::server_snapshot::{self, loader, rcon};

        let loader = match &self.loader {
            ServerLoaderInfo::Vanilla => server_snapshot::Loader {
                state: loader::State::Vanilla,
                kind: None,
                name: None,
                version: None,
            },
            ServerLoaderInfo::Unrecognized => server_snapshot::Loader {
                state: loader::State::Unrecognized,
                kind: None,
                name: None,
                version: None,
            },
            ServerLoaderInfo::Known(info) => server_snapshot::Loader {
                state: loader::State::Known,
                kind: Some(info.kind.as_str().to_owned()),
                name: Some(info.name.clone()),
                version: Some(info.version.clone()),
            },
        };
        let rcon = match self.rcon.as_ref().unwrap_or(&RconInfo::Disabled) {
            RconInfo::Disabled => server_snapshot::Rcon {
                status: rcon::Status::Disabled,
                port: None,
                masked_password: None,
            },
            RconInfo::Enabled {
                port,
                masked_password,
            } => server_snapshot::Rcon {
                status: rcon::Status::Enabled,
                port: Some(*port),
                masked_password: Some(masked_password.clone()),
            },
            RconInfo::ParseFailed => server_snapshot::Rcon {
                status: rcon::Status::ParseFailed,
                port: None,
                masked_password: None,
            },
            RconInfo::PropertiesParseFailed => server_snapshot::Rcon {
                status: rcon::Status::PropertiesParseFailed,
                port: None,
                masked_password: None,
            },
        };

        json::ServerSnapshot {
            name: self.name.clone(),
            path: self.path.clone(),
            minecraft_version: self.minecraft_version.clone(),
            metadata_version: self.metadata_version,
            loader,
            configuration: self
                .configuration
                .as_ref()
                .map(|cfg| server_snapshot::Configuration {
                    launch: cfg.launch,
                    conf: cfg.conf,
                }),
            rcon,
            start: self.start.as_ref().map(ToJson::to_json),
        }
    }
}

/// Renders a Minecraft Server metadata snapshot in Console mode (`Interactive` or `Plain`).
pub(crate) fn write_console(
    out: &mut impl Write,
    server: &ServerInfo,
    show_full_command: bool,
    remote: Option<&RemoteInfo>,
    mode: ConsoleMode,
) -> io::Result<()> {
    match mode {
        ConsoleMode::Interactive => write_interactive(out, server, show_full_command, remote),
        ConsoleMode::Plain => write_plain(out, server, show_full_command, remote),
    }
}

fn write_interactive(
    out: &mut impl Write,
    server: &ServerInfo,
    show_full_command: bool,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    if let Some(remote) = remote {
        remote.to_console(out, ConsoleMode::Interactive)?;
    }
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
    let mut output = ConsoleWriter::new(out);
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
        RconInfo::ParseFailed | RconInfo::PropertiesParseFailed => writeln!(
            output,
            "{}",
            line(&rich!("RCON: [parse failed](warning)"), &style)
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

fn write_plain(
    out: &mut impl Write,
    server: &ServerInfo,
    show_full_command: bool,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    let mut output = ConsoleWriter::new(out);
    writeln!(output, "Domain: server")?;
    writeln!(output, "Name: {}", text(&server.name))?;
    writeln!(output, "Path: {}", text(&server.path))?;
    writeln!(
        output,
        "Minecraft version: {}",
        text(&server.minecraft_version)
    )?;
    writeln!(output, "Metadata version: {}", server.metadata_version)?;
    match &server.loader {
        ServerLoaderInfo::Vanilla => writeln!(output, "Loader: vanilla")?,
        ServerLoaderInfo::Unrecognized => writeln!(output, "Loader: unrecognized")?,
        ServerLoaderInfo::Known(info) => writeln!(
            output,
            "Loader: {} {} ({})",
            info.kind.as_str(),
            text(&info.version),
            text(&info.name)
        )?,
    }
    if let Some(cfg) = &server.configuration {
        let launch = if cfg.launch { "configured" } else { "missing" };
        let conf = if cfg.conf { "configured" } else { "missing" };
        writeln!(
            output,
            "Configuration: launch.toml={launch}, conf.toml={conf}"
        )?;
    }
    match server.rcon.as_ref().unwrap_or(&RconInfo::Disabled) {
        RconInfo::Disabled => writeln!(output, "RCON: disabled")?,
        RconInfo::Enabled {
            port,
            masked_password,
        } => writeln!(
            output,
            "RCON: enabled (port={port}, password={})",
            text(masked_password)
        )?,
        RconInfo::ParseFailed => writeln!(output, "RCON: parse_failed")?,
        RconInfo::PropertiesParseFailed => writeln!(output, "RCON: properties_parse_failed")?,
    }
    if server.start.is_some() || show_full_command {
        let command = server
            .start
            .as_ref()
            .map(full_command)
            .unwrap_or_else(|| "unavailable".into());
        writeln!(output, "Start command: {command}")?;
    }
    drop(output);
    if let Some(remote) = remote {
        remote.to_console(out, ConsoleMode::Plain)?;
    }
    Ok(())
}
