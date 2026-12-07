//! Console and fixed-column TSV presentation of server status.

use std::{
    borrow::Cow,
    io::{self, Write},
};

use kacco::operations::shim::{
    Channel, Communication, CrashReportType, DetectedCrashReport, ExitReason, FullStatusOutput,
    FullStatusSnapshot, LiveEndpoints, LiveProcessStatus, NetworkStatus, PlannedPort, RconStatus,
    RuntimeChannel, RuntimeState, ServerObservedEndpoints, ServerPortSource, ServerStage, State,
};
use kacco_lib::local::mc::server::properties::RconEndpointConfig;

use crate::{
    display::{
        style::{OutputStyle, text, tsv},
        workspace::{
            console_origin, exit_label, listening, raw_origin, server_port_source, sockets, uptime,
        },
    },
    server::RemoteInfo,
    terminal,
};

const HEADERS: &str = "state\tminecraft_state\tserver\trun_id\tpid\tuptime_ms\tplanned_game_port\tplanned_game_port_source\tgame_listen\trcon_endpoint\trcon_listen\trcon_status\tlisteners\tdetail\torigin";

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

/// Builds semantic styled lines for a Minecraft server status block, shared by Console output,
/// `attach` `@status` cards, and focused child status panels.
pub(crate) fn styled_lines(
    _status: &FullStatusOutput,
    _remote: Option<&RemoteInfo>,
) -> Vec<crate::display::styled::StyledLine> {
    Vec::new()
}

fn write_console(
    output: &mut impl Write,
    status: &FullStatusOutput,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    let style = OutputStyle::new();
    let sep = style.muted("·");
    let server = match status {
        FullStatusOutput::NoManagedRun { server, .. } => {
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
                State::Running {
                    runtime: RuntimeState::Server { stage, .. },
                }
                | State::Stopping {
                    runtime: RuntimeState::Server { stage, .. },
                } => {
                    let minecraft = match stage {
                        ServerStage::StartingOrUnknown => style.muted("Starting or unknown"),
                        ServerStage::GeneratingChunks(progress) => {
                            style.normal(format_args!("Generating chunks ({progress}%)"))
                        }
                        ServerStage::Done => style.normal("Done"),
                        ServerStage::Stopping => style.normal("Stopping"),
                        ServerStage::Exited => style.normal("Exited"),
                    };
                    write!(output, " {sep} {minecraft}")?;
                }
                State::Running { .. } | State::Stopping { .. } => {}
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
    writeln!(
        output,
        "{}{}",
        style.muted("Origin:    "),
        console_origin(&style, &full.snapshot.origin)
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
                full.snapshot
                    .state
                    .rcon_status()
                    .unwrap_or(RconStatus::Unknown),
            )?;
        }
        if let RuntimeChannel::Server {
            communication,
            actual,
        } = full.snapshot.channel
        {
            let channel = match actual {
                Channel::Rcon => "rcon",
                Channel::Stdin => "stdin",
            };
            let policy = match communication {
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
        }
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
    let LiveEndpoints::Server {
        game_port,
        rcon_config,
        network,
    } = &process.endpoints
    else {
        return Ok(());
    };
    let planned = game_port.map_or_else(
        || style.muted("unknown"),
        |planned| {
            style.normal(format_args!(
                "{} ({})",
                planned.port,
                server_port_source(planned.source)
            ))
        },
    );
    write!(output, "{}{planned}", style.muted("Game port: "))?;
    match network {
        NetworkStatus::Observed { java_listen, .. } if game_port.is_none() => {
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
        NetworkStatus::Observed {
            endpoints: ServerObservedEndpoints { game_listen, .. },
            java_listen,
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
        NetworkStatus::Unavailable => {
            write!(output, " {sep} {}", style.muted("listen unknown"))?
        }
    }
    writeln!(output)?;
    write!(output, "{}", style.muted("RCON:      "))?;
    match rcon_config {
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
            let listen = match network {
                NetworkStatus::Observed {
                    endpoints:
                        ServerObservedEndpoints {
                            rcon_listen: Some(addresses),
                            ..
                        },
                    ..
                } => listening(style, addresses),
                NetworkStatus::Observed {
                    endpoints: ServerObservedEndpoints { rcon_listen: None, .. },
                    ..
                }
                | NetworkStatus::Unavailable => style.muted("listen unknown"),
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

pub(crate) fn write_raw(output: &mut impl Write, status: &FullStatusOutput, headers: bool) -> io::Result<()> {
    if headers {
        writeln!(output, "{HEADERS}")?;
    }
    let fields = match status {
        FullStatusOutput::NoManagedRun { server, .. } => {
            let mut fields = [const { Cow::Borrowed("") }; 15];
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

fn raw_fields(full: &FullStatusSnapshot) -> [Cow<'_, str>; 15] {
    let snapshot = &full.snapshot;
    let (state, minecraft, detail) = match &snapshot.state {
        State::Running { runtime } | State::Stopping { runtime } => {
            let state = if matches!(snapshot.state, State::Running { .. }) {
                "running"
            } else {
                "stopping"
            };
            let (minecraft, detail) = match runtime.server_stage() {
                Some(ServerStage::StartingOrUnknown) | None => ("", Cow::Borrowed("")),
                Some(ServerStage::GeneratingChunks(progress)) => {
                    ("generating_chunks", format!("progress={progress}%").into())
                }
                Some(ServerStage::Done) => ("done", "".into()),
                Some(ServerStage::Stopping) => ("stopping", "".into()),
                Some(ServerStage::Exited) => ("exited", "".into()),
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
    let (planned, game, endpoint_col, rcon): (
        Option<PlannedPort<ServerPortSource>>,
        Cow<'_, str>,
        Cow<'_, str>,
        Cow<'_, str>,
    ) = match process.map(|process| &process.endpoints) {
        Some(LiveEndpoints::Server {
            game_port,
            rcon_config,
            network,
        }) => {
            let (game, rcon) = match network {
                NetworkStatus::Observed {
                    endpoints:
                        ServerObservedEndpoints {
                            game_listen,
                            rcon_listen,
                        },
                    ..
                } => (
                    sockets(game_listen, ",").to_string().into(),
                    rcon_listen
                        .as_deref()
                        .map_or_else(|| "".into(), |addrs| sockets(addrs, ",").to_string().into()),
                ),
                NetworkStatus::Unavailable => ("".into(), "".into()),
            };
            let endpoint_col = match rcon_config {
                RconEndpointConfig::Configured { host, port, .. } => endpoint(host, *port).into(),
                RconEndpointConfig::Disabled | RconEndpointConfig::Invalid => "".into(),
            };
            (*game_port, game, endpoint_col, rcon)
        }
        _ => (None, "".into(), "".into(), "".into()),
    };
    let rcon_status = match process.and_then(|_| snapshot.state.rcon_status()) {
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
            .map(|planned| server_port_source(planned.source).into())
            .unwrap_or_default(),
        game,
        endpoint_col,
        rcon,
        rcon_status.into(),
        live.map(|live| live.listeners.to_string().into())
            .unwrap_or_default(),
        detail,
        raw_origin(&snapshot.origin),
    ]
}

fn endpoint(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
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
        ExitReason::KilledByKacco { .. } => {
            format!("killed_by_kacco;code={}", reason.shell_code()).into()
        }
        ExitReason::KilledByUser => "killed_by_user".into(),
    }
}
