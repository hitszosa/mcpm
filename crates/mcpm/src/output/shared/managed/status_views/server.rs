//! Console (`Interactive` and `Plain`) presentation and reusable styled blocks for managed
//! Minecraft Server status.

use std::io::{self, Write};

use kacco::operations::shim::{
    CrashReportType, DetectedCrashReport, ExitReason, FullStatusOutput, LiveEndpoints,
    LiveProcessStatus, NetworkStatus, RconStatus, RuntimeChannel, RuntimeState,
    ServerObservedEndpoints, ServerStage, State,
};
use kacco_lib::local::mc::server::properties::RconEndpointConfig;
use kacco_rich::Role;

use super::{
    push_process_header, push_remote_suffix, push_restarting_or_exited_header, push_sep,
    write_plain_planned_port, write_plain_process_header, write_plain_restarting_or_exited,
};
use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
        styled::{StyledLine, StyledSegment, write_styled_lines},
    },
    output::{
        ConsoleMode, StableLabel, ToConsole,
        shared::{
            managed::status::{format_endpoint, format_origin},
            workspace::{push_origin_segments, sockets, state_role},
        },
    },
    server::RemoteInfo,
};

/// Renders a Minecraft Server status snapshot in Console mode (`Interactive` or `Plain`).
pub(crate) fn write_console(
    out: &mut impl Write,
    status: &FullStatusOutput,
    remote: Option<&RemoteInfo>,
    mode: ConsoleMode,
) -> io::Result<()> {
    match mode {
        ConsoleMode::Interactive => write_styled_lines(
            &mut ConsoleWriter::new(out),
            &OutputStyle::new(),
            &styled_lines(status, remote),
        ),
        ConsoleMode::Plain => write_plain(out, status, remote),
    }
}

/// Builds semantic styled lines for a Minecraft server status block, shared by Console output,
/// `attach` `@status` cards, and focused child status panels.
pub(crate) fn styled_lines(
    status: &FullStatusOutput,
    remote: Option<&RemoteInfo>,
) -> Vec<StyledLine> {
    let mut lines = Vec::new();
    let mut header = Vec::new();
    let server = match status {
        FullStatusOutput::NoManagedRun { server, .. } => {
            header.push(StyledSegment::role(Role::Muted, "No managed run"));
            server
        }
        FullStatusOutput::Managed(full) => {
            let state = &full.snapshot.state;
            header.push(StyledSegment::role(state_role(state), state.label()));
            match state {
                State::Running {
                    runtime: RuntimeState::Server { stage, .. },
                }
                | State::Stopping {
                    runtime: RuntimeState::Server { stage, .. },
                } => {
                    push_sep(&mut header);
                    header.push(match stage {
                        ServerStage::StartingOrUnknown => {
                            StyledSegment::role(Role::Muted, "Starting or unknown")
                        }
                        ServerStage::GeneratingChunks(progress) => StyledSegment::role(
                            Role::Normal,
                            format!("Generating chunks ({progress}%)"),
                        ),
                        ServerStage::Done => StyledSegment::role(Role::Normal, "Done"),
                        ServerStage::Stopping => StyledSegment::role(Role::Normal, "Stopping"),
                        ServerStage::Exited => StyledSegment::role(Role::Normal, "Exited"),
                    });
                }
                State::Restarting { .. } | State::Exited { .. } => {
                    push_restarting_or_exited_header(&mut header, state);
                }
                State::Running { .. } | State::Stopping { .. } | State::Killing => {}
            }
            &full.snapshot.reference.server
        }
    };
    lines.push(header);

    let mut server_line = vec![
        StyledSegment::role(Role::Muted, "Server:    "),
        StyledSegment::role(Role::Muted, text(&server.to_string_lossy())),
    ];
    push_remote_suffix(&mut server_line, remote);
    lines.push(server_line);

    let FullStatusOutput::Managed(full) = status else {
        return lines;
    };
    lines.push(vec![
        StyledSegment::role(Role::Muted, "Run ID:    "),
        StyledSegment::role(Role::Muted, text(&full.snapshot.reference.run_id)),
    ]);

    let mut origin_line = vec![StyledSegment::role(Role::Muted, "Origin:    ")];
    push_origin_segments(&mut origin_line, &full.snapshot.origin);
    lines.push(origin_line);

    if let Some(crash_reports) = state_crash_reports(&full.snapshot.state) {
        push_crash_reports(&mut lines, crash_reports);
    }
    if let Some(live) = &full.live {
        if let Some(process) = &live.process {
            push_process_lines(
                &mut lines,
                process,
                full.snapshot
                    .state
                    .rcon_status()
                    .unwrap_or(RconStatus::Unknown),
            );
        }
        if let RuntimeChannel::Server {
            communication,
            actual,
        } = full.snapshot.channel
        {
            lines.push(vec![
                StyledSegment::role(Role::Muted, "Channel:   "),
                StyledSegment::role(
                    Role::Normal,
                    format!(
                        "{} (policy: {})",
                        actual.stable_label(),
                        communication.stable_label()
                    ),
                ),
            ]);
        }
        lines.push(vec![
            StyledSegment::role(Role::Muted, "Listeners: "),
            StyledSegment::role(Role::Normal, live.listeners.to_string()),
        ]);
    }
    lines
}

fn write_plain(
    out: &mut impl Write,
    status: &FullStatusOutput,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    let mut output = ConsoleWriter::new(out);
    writeln!(output, "domain: server")?;
    let FullStatusOutput::Managed(full) = status else {
        let server = match status {
            FullStatusOutput::NoManagedRun { server, .. } => server,
            FullStatusOutput::Managed(_) => unreachable!(),
        };
        writeln!(output, "state: no_managed_run")?;
        writeln!(output, "server: {}", text(&server.to_string_lossy()))?;
        drop(output);
        if let Some(remote) = remote {
            remote.to_console(out, ConsoleMode::Plain)?;
        }
        return Ok(());
    };

    let state = &full.snapshot.state;
    writeln!(output, "state: {}", state.stable_label())?;
    match state {
        State::Running {
            runtime: RuntimeState::Server { stage, .. },
        }
        | State::Stopping {
            runtime: RuntimeState::Server { stage, .. },
        } => match stage {
            ServerStage::GeneratingChunks(progress) => {
                writeln!(output, "stage: generating_chunks ({progress}%)")?;
            }
            _ => writeln!(output, "stage: {}", stage.stable_label())?,
        },
        State::Restarting { .. } | State::Exited { .. } => {
            write_plain_restarting_or_exited(&mut output, state)?;
        }
        State::Running { .. } | State::Stopping { .. } | State::Killing => {}
    }

    writeln!(
        output,
        "server: {}",
        text(&full.snapshot.reference.server.to_string_lossy())
    )?;
    writeln!(output, "run_id: {}", text(&full.snapshot.reference.run_id))?;
    writeln!(output, "origin: {}", text(&format_origin(&full.snapshot.origin)))?;

    if let Some(reports) = state_crash_reports(state) {
        for report in reports {
            match &report.analysis {
                Ok(analysis) => {
                    write!(
                        output,
                        "crash_report: type={} path={}",
                        analysis.report_type.stable_label(),
                        text(&report.path)
                    )?;
                    if let Some(desc) = &analysis.desc {
                        write!(output, " desc={}", text(desc))?;
                    }
                    writeln!(output)?;
                }
                Err(error) => {
                    writeln!(
                        output,
                        "crash_report: type=unparsed path={} error={}",
                        text(&report.path),
                        text(&error.message)
                    )?;
                }
            }
        }
    }

    if let Some(live) = &full.live {
        if let Some(process) = &live.process {
            write_plain_process(
                &mut output,
                process,
                state.rcon_status().unwrap_or(RconStatus::Unknown),
            )?;
        }
        if let RuntimeChannel::Server {
            communication,
            actual,
        } = full.snapshot.channel
        {
            writeln!(
                output,
                "channel: {} (policy={})",
                actual.stable_label(),
                communication.stable_label()
            )?;
        }
        writeln!(output, "listeners: {}", live.listeners)?;
    }

    drop(output);
    if let Some(remote) = remote {
        remote.to_console(out, ConsoleMode::Plain)?;
    }
    Ok(())
}

fn write_plain_process(
    output: &mut ConsoleWriter<'_>,
    process: &LiveProcessStatus,
    rcon_status: RconStatus,
) -> io::Result<()> {
    write_plain_process_header(output, process)?;
    let LiveEndpoints::Server {
        game_port,
        rcon_config,
        network,
    } = &process.endpoints
    else {
        return Ok(());
    };
    write_plain_planned_port(
        output,
        game_port.map(|planned| (planned.port, planned.source.stable_label())),
    )?;
    match network {
        NetworkStatus::Observed {
            endpoints: ServerObservedEndpoints { game_listen, .. },
            java_listen,
        } => {
            if game_listen.is_empty() {
                writeln!(output, "listen: not_listening")?;
            } else {
                writeln!(output, "listen: {}", sockets(game_listen, ", "))?;
            }
            if (game_port.is_none() || game_listen.is_empty()) && !java_listen.is_empty() {
                writeln!(output, "java_listen: {}", sockets(java_listen, ", "))?;
            }
        }
        NetworkStatus::Unavailable => {
            writeln!(output, "listen: unknown")?;
        }
    }
    match rcon_config {
        RconEndpointConfig::Disabled => writeln!(output, "rcon: disabled")?,
        RconEndpointConfig::Invalid => writeln!(output, "rcon: invalid")?,
        RconEndpointConfig::Configured {
            host,
            port,
            default_port,
        } => {
            let ep = text(&format_endpoint(host, *port));
            let listen_str = match network {
                NetworkStatus::Observed {
                    endpoints:
                        ServerObservedEndpoints {
                            rcon_listen: Some(addresses),
                            ..
                        },
                    ..
                } => {
                    if addresses.is_empty() {
                        "not_listening".to_owned()
                    } else {
                        sockets(addresses, ", ").to_string()
                    }
                }
                NetworkStatus::Observed {
                    endpoints: ServerObservedEndpoints { rcon_listen: None, .. },
                    ..
                }
                | NetworkStatus::Unavailable => "unknown".to_owned(),
            };
            let status_str = rcon_status.stable_label();
            if *default_port {
                writeln!(
                    output,
                    "rcon: {ep} (default, listen={listen_str}, status={status_str})"
                )?;
            } else {
                writeln!(output, "rcon: {ep} (listen={listen_str}, status={status_str})")?;
            }
        }
    }
    Ok(())
}

fn listening_segment(addresses: &[std::net::SocketAddr]) -> StyledSegment {
    if addresses.is_empty() {
        StyledSegment::role(Role::Muted, "not listening")
    } else {
        StyledSegment::role(Role::Normal, format!("listening {}", sockets(addresses, ", ")))
    }
}

fn push_process_lines(
    lines: &mut Vec<StyledLine>,
    process: &LiveProcessStatus,
    rcon_status: RconStatus,
) {
    push_process_header(lines, "Process:   ", process);

    let LiveEndpoints::Server {
        game_port,
        rcon_config,
        network,
    } = &process.endpoints
    else {
        return;
    };

    let mut game_line = vec![
        StyledSegment::role(Role::Muted, "Game port: "),
        game_port.map_or_else(
            || StyledSegment::role(Role::Muted, "unknown"),
            |planned| {
                StyledSegment::role(
                    Role::Normal,
                    format!("{} ({})", planned.port, planned.source.stable_label()),
                )
            },
        ),
    ];
    match network {
        NetworkStatus::Observed { java_listen, .. } if game_port.is_none() => {
            if !java_listen.is_empty() {
                push_sep(&mut game_line);
                game_line.push(StyledSegment::role(
                    Role::Normal,
                    format!("java listening {}", sockets(java_listen, ", ")),
                ));
            }
        }
        NetworkStatus::Observed {
            endpoints: ServerObservedEndpoints { game_listen, .. },
            java_listen,
        } => {
            push_sep(&mut game_line);
            game_line.push(listening_segment(game_listen));
            if game_listen.is_empty() && !java_listen.is_empty() {
                push_sep(&mut game_line);
                game_line.push(StyledSegment::role(
                    Role::Normal,
                    format!("java listening {}", sockets(java_listen, ", ")),
                ));
            }
        }
        NetworkStatus::Unavailable => {
            push_sep(&mut game_line);
            game_line.push(StyledSegment::role(Role::Muted, "listen unknown"));
        }
    }
    lines.push(game_line);

    let mut rcon_line = vec![StyledSegment::role(Role::Muted, "RCON:      ")];
    match rcon_config {
        RconEndpointConfig::Disabled => {
            rcon_line.push(StyledSegment::role(Role::Muted, "disabled"));
        }
        RconEndpointConfig::Invalid => {
            rcon_line.push(StyledSegment::role(Role::Warning, "invalid"));
        }
        RconEndpointConfig::Configured {
            host,
            port,
            default_port,
        } => {
            rcon_line.push(StyledSegment::role(
                Role::Normal,
                text(&format_endpoint(host, *port)),
            ));
            if *default_port {
                rcon_line.push(StyledSegment::plain(" "));
                rcon_line.push(StyledSegment::role(Role::Muted, "(default)"));
            }
            push_sep(&mut rcon_line);
            rcon_line.push(match network {
                NetworkStatus::Observed {
                    endpoints:
                        ServerObservedEndpoints {
                            rcon_listen: Some(addresses),
                            ..
                        },
                    ..
                } => listening_segment(addresses),
                NetworkStatus::Observed {
                    endpoints: ServerObservedEndpoints { rcon_listen: None, .. },
                    ..
                }
                | NetworkStatus::Unavailable => StyledSegment::role(Role::Muted, "listen unknown"),
            });
            push_sep(&mut rcon_line);
            rcon_line.push(match rcon_status {
                RconStatus::Unavailable => StyledSegment::role(Role::Muted, "unavailable"),
                RconStatus::Unknown => StyledSegment::role(Role::Muted, "unknown"),
                RconStatus::Connected => StyledSegment::role(Role::Success, "connected"),
            });
        }
    }
    lines.push(rcon_line);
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

fn push_crash_reports(lines: &mut Vec<StyledLine>, reports: &[DetectedCrashReport]) {
    let multiple = reports.len() > 1;
    for (index, report) in reports.iter().enumerate() {
        let label = if multiple {
            let prefix = format!("Crash #{}:", index + 1);
            format!("{prefix:<10} ")
        } else {
            "Crash:     ".to_owned()
        };
        let mut line = vec![StyledSegment::role(Role::Muted, label)];
        match &report.analysis {
            Ok(analysis) => {
                let (kind, role) = match analysis.report_type {
                    CrashReportType::Watchdog => ("Watchdog", Role::Danger),
                    CrashReportType::Others => ("Others", Role::Danger),
                    CrashReportType::Unknown => ("Unknown", Role::Warning),
                };
                line.push(StyledSegment::role(role, kind));
                if let Some(desc) = &analysis.desc {
                    push_sep(&mut line);
                    line.push(StyledSegment::role(Role::Normal, text(desc)));
                }
                push_sep(&mut line);
                line.push(StyledSegment::role(Role::Muted, text(&report.path)));
            }
            Err(_) => {
                line.push(StyledSegment::role(Role::Warning, "Unparsed"));
                push_sep(&mut line);
                line.push(StyledSegment::role(Role::Muted, text(&report.path)));
            }
        }
        lines.push(line);
    }
}
