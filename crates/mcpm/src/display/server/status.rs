//! Console and fixed-column TSV presentation of server status.

use std::{
    borrow::Cow,
    fmt::{self, Display},
    io::{self, Write},
    net::SocketAddr,
};

use mcpm_backend::operations::server::shim::{
    Channel, Communication, CrashReportType, DetectedCrashReport, ExitReason, FullStatusOutput,
    FullStatusSnapshot, LiveProcessStatus, NetworkObservation, PlannedPortSource, RconStatus,
    ServerStatus, State,
};
use mcpm_lib::local::mc::server::properties::RconEndpointConfig;

use crate::{
    display::style::{OutputStyle, text, tsv},
    server::RemoteInfo,
    terminal,
};

const HEADERS: &str = "state\tminecraft_state\tserver\trun_id\tpid\tuptime_ms\tplanned_game_port\tplanned_game_port_source\tgame_listen\trcon_endpoint\trcon_listen\trcon_status\tlisteners\tdetail";

pub(crate) fn write(
    output: &mut impl Write,
    status: &FullStatusOutput,
    remote: Option<&RemoteInfo>,
    headers: bool,
) -> io::Result<()> {
    if terminal::stdout_is_tty() {
        write_console(output, status, remote)
    } else {
        write_raw(output, status, headers)
    }
}

fn write_console(
    output: &mut impl Write,
    status: &FullStatusOutput,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    let style = OutputStyle::new();
    let sep = style.muted("·");
    let server = match status {
        FullStatusOutput::NoManagedRun { server } => {
            writeln!(output, "{}", style.muted("No managed run"))?;
            server
        }
        FullStatusOutput::Managed(full) => {
            let state = &full.snapshot.state;
            let title = match state {
                State::Running { .. } => style.success(state.label()),
                State::Stopping { .. } | State::Restarting { .. } => style.warning(state.label()),
                State::Killing => style.danger(state.label()),
                State::Exited {
                    reason: ExitReason::Exited,
                } => style.muted(state.label()),
                State::Exited { .. } => style.danger(state.label()),
            };
            write!(output, "{title}")?;
            match state {
                State::Running { server_status, .. } | State::Stopping { server_status, .. } => {
                    let minecraft = match server_status {
                        ServerStatus::StartingOrUnknown => style.muted("Starting or unknown"),
                        ServerStatus::GeneratingChunks(progress) => {
                            style.normal(format_args!("Generating chunks ({progress}%)"))
                        }
                        ServerStatus::Done => style.normal("Done"),
                        ServerStatus::Stopping => style.normal("Stopping"),
                        ServerStatus::Exited => style.normal("Exited"),
                    };
                    write!(output, " {sep} {minecraft}")?;
                }
                State::Restarting {
                    previous_exit,
                    rule,
                    attempt,
                    remaining_ms,
                    ..
                } => {
                    let seconds = *remaining_ms as f64 / 1000.0;
                    let rule = text(rule);
                    write!(
                        output,
                        " {sep} {} {sep} {}",
                        style.important(format_args!(
                            "in {seconds:.1}s (rule: {rule}, attempt #{attempt})"
                        )),
                        style.normal(exit_label(previous_exit))
                    )?;
                }
                State::Exited { reason } => {
                    write!(output, " {sep} {}", style.normal(exit_label(reason)))?
                }
                State::Killing => {}
            }
            writeln!(output)?;
            &full.snapshot.reference.server
        }
    };
    write!(
        output,
        "{}{}",
        style.muted("Server:    "),
        style.muted(text(&server.to_string_lossy()))
    )?;
    if let Some(remote) = remote {
        let destination = remote.destination.as_deref().unwrap_or("remote");
        write!(
            output,
            " {}",
            style.muted(format_args!("({})", text(destination)))
        )?;
    }
    writeln!(output)?;
    let FullStatusOutput::Managed(full) = status else {
        return Ok(());
    };
    writeln!(
        output,
        "{}{}",
        style.muted("Run ID:    "),
        style.muted(text(&full.snapshot.reference.run_id))
    )?;
    if let Some(crash_reports) = state_crash_reports(&full.snapshot.state) {
        write_crash_reports(output, &style, &sep, crash_reports)?;
    }
    if let Some(live) = &full.live {
        if let Some(process) = &live.process {
            write_process(
                output,
                &style,
                &sep,
                process,
                full.snapshot.state.rcon_status(),
            )?;
        }
        let channel = match full.snapshot.actual_channel {
            Channel::Rcon => "rcon",
            Channel::Stdin => "stdin",
        };
        let policy = match full.snapshot.communication {
            Communication::Auto => "auto",
            Communication::Rcon => "rcon",
            Communication::Stdin => "stdin",
        };
        writeln!(
            output,
            "{}{}",
            style.muted("Channel:   "),
            style.normal(format_args!("{channel} (policy: {policy})"))
        )?;
        writeln!(
            output,
            "{}{}",
            style.muted("Listeners: "),
            style.normal(live.listeners)
        )?;
    }
    Ok(())
}

fn write_process(
    output: &mut impl Write,
    style: &OutputStyle,
    sep: &str,
    process: &LiveProcessStatus,
    rcon_status: RconStatus,
) -> io::Result<()> {
    writeln!(
        output,
        "{}{} {sep} {}",
        style.muted("Process:   "),
        style.important(format_args!("PID {}", process.pid)),
        style.normal(format_args!("up {}", uptime(process.uptime_ms)))
    )?;
    let planned = process.planned_game_port.map_or_else(
        || style.muted("unknown"),
        |planned| {
            style.normal(format_args!(
                "{} ({})",
                planned.port,
                port_source(planned.source)
            ))
        },
    );
    write!(output, "{}{planned}", style.muted("Game port: "))?;
    match &process.network {
        NetworkObservation::Observed { java_listen, .. } if process.planned_game_port.is_none() => {
            if !java_listen.is_empty() {
                write!(
                    output,
                    " {sep} {}",
                    style.normal(format_args!(
                        "java listening {}",
                        sockets(java_listen, ", ")
                    ))
                )?;
            }
        }
        NetworkObservation::Observed {
            game_listen,
            java_listen,
            ..
        } => {
            write!(output, " {sep} {}", listening(style, game_listen))?;
            if game_listen.is_empty() && !java_listen.is_empty() {
                write!(
                    output,
                    " {sep} {}",
                    style.normal(format_args!(
                        "java listening {}",
                        sockets(java_listen, ", ")
                    ))
                )?;
            }
        }
        NetworkObservation::Unavailable => {
            write!(output, " {sep} {}", style.muted("listen unknown"))?
        }
    }
    writeln!(output)?;
    write!(output, "{}", style.muted("RCON:      "))?;
    match &process.rcon_config {
        RconEndpointConfig::Disabled => writeln!(output, "{}", style.muted("disabled")),
        RconEndpointConfig::Invalid => writeln!(output, "{}", style.warning("invalid")),
        RconEndpointConfig::Configured {
            host,
            port,
            default_port,
        } => {
            write!(output, "{}", style.normal(text(&endpoint(host, *port))))?;
            if *default_port {
                write!(output, " {}", style.muted("(default)"))?;
            }
            let listen = match &process.network {
                NetworkObservation::Observed {
                    rcon_listen: Some(addresses),
                    ..
                } => listening(style, addresses),
                NetworkObservation::Observed {
                    rcon_listen: None, ..
                }
                | NetworkObservation::Unavailable => style.muted("listen unknown"),
            };
            let connection = match rcon_status {
                RconStatus::Unavailable => style.muted("unavailable"),
                RconStatus::Unknown => style.muted("unknown"),
                RconStatus::Connected => style.success("connected"),
            };
            writeln!(output, " {sep} {listen} {sep} {connection}")
        }
    }
}

fn write_raw(output: &mut impl Write, status: &FullStatusOutput, headers: bool) -> io::Result<()> {
    if headers {
        writeln!(output, "{HEADERS}")?;
    }
    let fields = match status {
        FullStatusOutput::NoManagedRun { server } => {
            let mut fields = [const { Cow::Borrowed("") }; 14];
            fields[0] = "no_managed_run".into();
            fields[2] = server.to_string_lossy();
            fields
        }
        FullStatusOutput::Managed(full) => raw_fields(full),
    };
    for (index, field) in fields.iter().enumerate() {
        if index != 0 {
            write!(output, "\t")?;
        }
        write!(output, "{}", tsv(field))?;
    }
    writeln!(output)
}

fn raw_fields(full: &FullStatusSnapshot) -> [Cow<'_, str>; 14] {
    let snapshot = &full.snapshot;
    let (state, minecraft, detail) = match &snapshot.state {
        State::Running { server_status, .. } | State::Stopping { server_status, .. } => {
            let state = if matches!(snapshot.state, State::Running { .. }) { "running" } else { "stopping" };
            let (minecraft, detail) = match server_status {
                ServerStatus::StartingOrUnknown => ("", Cow::Borrowed("")),
                ServerStatus::GeneratingChunks(progress) => ("generating_chunks", format!("progress={progress}%").into()),
                ServerStatus::Done => ("done", "".into()),
                ServerStatus::Stopping => ("stopping", "".into()),
                ServerStatus::Exited => ("exited", "".into()),
            };
            (state, minecraft, detail)
        }
        State::Killing => ("killing", "", "".into()),
        State::Restarting { previous_exit, rule, attempt, delay_ms, remaining_ms } => (
            "restarting", "", format!("previous_exit={};rule={rule};attempt={attempt};delay_ms={delay_ms};remaining_ms={remaining_ms}", raw_exit(previous_exit)).into(),
        ),
        State::Exited { reason } => ("exited", "", raw_exit(reason)),
    };
    let live = full.live.as_ref();
    let process = live.and_then(|live| live.process.as_ref());
    let planned = process.and_then(|process| process.planned_game_port);
    let (game, rcon) = match process.map(|process| &process.network) {
        Some(NetworkObservation::Observed {
            game_listen,
            rcon_listen,
            ..
        }) => (
            sockets(game_listen, ",").to_string().into(),
            rcon_listen
                .as_deref()
                .map_or_else(|| "".into(), |addrs| sockets(addrs, ",").to_string().into()),
        ),
        Some(NetworkObservation::Unavailable) | None => ("".into(), "".into()),
    };
    let endpoint = match process.map(|process| &process.rcon_config) {
        Some(RconEndpointConfig::Configured { host, port, .. }) => endpoint(host, *port).into(),
        Some(RconEndpointConfig::Disabled | RconEndpointConfig::Invalid) | None => "".into(),
    };
    let rcon_status = match process.map(|_| snapshot.state.rcon_status()) {
        Some(RconStatus::Unavailable) => "unavailable",
        Some(RconStatus::Connected) => "connected",
        Some(RconStatus::Unknown) | None => "",
    };
    [
        state.into(),
        minecraft.into(),
        snapshot.reference.server.to_string_lossy(),
        snapshot.reference.run_id.as_str().into(),
        process
            .map(|process| process.pid.to_string().into())
            .unwrap_or_default(),
        process
            .map(|process| process.uptime_ms.to_string().into())
            .unwrap_or_default(),
        planned
            .map(|planned| planned.port.to_string().into())
            .unwrap_or_default(),
        planned
            .map(|planned| port_source(planned.source).into())
            .unwrap_or_default(),
        game,
        endpoint,
        rcon,
        rcon_status.into(),
        live.map(|live| live.listeners.to_string().into())
            .unwrap_or_default(),
        detail,
    ]
}

fn port_source(source: PlannedPortSource) -> &'static str {
    match source {
        PlannedPortSource::Argument => "argument",
        PlannedPortSource::Properties => "properties",
    }
}

fn endpoint(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

// TCP observations already arrive in sorted SocketAddr order from the Host.
fn sockets<'a>(addresses: &'a [SocketAddr], separator: &'a str) -> impl Display + 'a {
    fmt::from_fn(move |f| {
        if let Some((first, rest)) = addresses.split_first() {
            write!(f, "{first}")?;
            for addr in rest {
                write!(f, "{separator}{addr}")?;
            }
        }
        Ok(())
    })
}

fn listening(style: &OutputStyle, addresses: &[SocketAddr]) -> String {
    if addresses.is_empty() {
        style.muted("not listening")
    } else {
        style.normal(format_args!("listening {}", sockets(addresses, ", ")))
    }
}

fn uptime(ms: u64) -> impl Display {
    let seconds = ms / 1000;
    let (h, m, s) = (seconds / 3600, (seconds / 60) % 60, seconds % 60);
    fmt::from_fn(move |f| match (h, m) {
        (0, 0) => write!(f, "{s}s"),
        (0, _) => write!(f, "{m}m {s}s"),
        _ => write!(f, "{h}h {m}m {s}s"),
    })
}

fn state_crash_reports(state: &State) -> Option<&[DetectedCrashReport]> {
    let reports = match state {
        State::Exited {
            reason: ExitReason::Crashed { crash_reports, .. },
        }
        | State::Restarting {
            previous_exit: ExitReason::Crashed { crash_reports, .. },
            ..
        } => crash_reports.as_slice(),
        _ => return None,
    };
    (!reports.is_empty()).then_some(reports)
}

fn write_crash_reports(
    output: &mut impl Write,
    style: &OutputStyle,
    sep: &str,
    reports: &[DetectedCrashReport],
) -> io::Result<()> {
    let multiple = reports.len() > 1;
    for (index, report) in reports.iter().enumerate() {
        let label = if multiple {
            let prefix = format!("Crash #{}:", index + 1);
            format!("{prefix:<10} ")
        } else {
            "Crash:     ".to_owned()
        };
        write!(output, "{}", style.muted(&label))?;
        match &report.analysis {
            Ok(analysis) => {
                let kind = match analysis.report_type {
                    CrashReportType::Watchdog => style.danger("Watchdog"),
                    CrashReportType::Others => style.danger("Others"),
                    CrashReportType::Unknown => style.warning("Unknown"),
                };
                write!(output, "{kind}")?;
                if let Some(desc) = &analysis.desc {
                    write!(output, " {sep} {}", style.normal(text(desc)))?;
                }
                writeln!(output, " {sep} {}", style.muted(text(&report.path)))?;
            }
            Err(_) => {
                writeln!(
                    output,
                    "{} {sep} {}",
                    style.warning("Unparsed"),
                    style.muted(text(&report.path))
                )?;
            }
        }
    }
    Ok(())
}

fn exit_label(reason: &ExitReason) -> impl Display + '_ {
    fmt::from_fn(move |f| match reason {
        ExitReason::Exited => f.write_str("Clean exit (exit code 0)"),
        ExitReason::Crashed {
            code,
            crash_reports,
        } => {
            if crash_reports.iter().any(DetectedCrashReport::is_watchdog) {
                write!(f, "Crashed (Watchdog, exit code {code})")
            } else {
                write!(f, "Crashed (exit code {code})")
            }
        }
        ExitReason::KilledByMcpm { .. } => {
            write!(f, "Killed by MCPM (exit code {})", reason.shell_code())
        }
        ExitReason::KilledByUser => f.write_str("Killed externally"),
    })
}

fn raw_exit(reason: &ExitReason) -> Cow<'static, str> {
    match reason {
        ExitReason::Exited => "exited".into(),
        ExitReason::Crashed {
            code,
            crash_reports,
        } => {
            if crash_reports.is_empty() {
                format!("crashed;code={code}").into()
            } else {
                let items: Vec<String> = crash_reports
                    .iter()
                    .map(|report| {
                        let kind = match &report.analysis {
                            Ok(analysis) => match analysis.report_type {
                                CrashReportType::Watchdog => "watchdog",
                                CrashReportType::Others => "others",
                                CrashReportType::Unknown => "unknown",
                            },
                            Err(_) => "error",
                        };
                        format!("{kind}:{}", report.path)
                    })
                    .collect();
                format!("crashed;code={code};crash_reports={}", items.join(",")).into()
            }
        }
        ExitReason::KilledByMcpm { .. } => {
            format!("killed_by_mcpm;code={}", reason.shell_code()).into()
        }
        ExitReason::KilledByUser => "killed_by_user".into(),
    }
}
