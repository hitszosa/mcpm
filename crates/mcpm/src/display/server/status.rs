//! Console and fixed-column TSV presentation of server status.

use std::{
    borrow::Cow,
    io::{self, Write},
};

use kacco::operations::shim::{
    Channel, Communication, CrashReportType, DetectedCrashReport, ExitReason, FullStatusOutput,
    FullStatusSnapshot, LaunchOrigin, LiveEndpoints, LiveProcessStatus, NetworkStatus,
    PlannedPort, RconStatus, RuntimeChannel, RuntimeState, ServerObservedEndpoints,
    ServerPortSource, ServerStage, State,
};
use kacco_lib::local::mc::server::properties::RconEndpointConfig;
use kacco_rich::Role;

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text, tsv},
        styled::{StyledLine, StyledSegment, write_styled_lines},
        workspace::{exit_label, raw_origin, server_port_source, sockets, uptime},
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
                State::Running { .. } | State::Stopping { .. } | State::Killing => {}
                State::Restarting {
                    previous_exit,
                    rule,
                    attempt,
                    remaining_ms,
                    ..
                } => {
                    let seconds = *remaining_ms as f64 / 1000.0;
                    let rule = text(rule);
                    push_sep(&mut header);
                    header.push(StyledSegment::role(
                        Role::Important,
                        format!("in {seconds:.1}s (rule: {rule}, attempt #{attempt})"),
                    ));
                    push_sep(&mut header);
                    header.push(StyledSegment::role(
                        Role::Normal,
                        exit_label(previous_exit).to_string(),
                    ));
                }
                State::Exited { reason } => {
                    push_sep(&mut header);
                    header.push(StyledSegment::role(
                        Role::Normal,
                        exit_label(reason).to_string(),
                    ));
                }
            }
            &full.snapshot.reference.server
        }
    };
    lines.push(header);

    let mut server_line = vec![
        StyledSegment::role(Role::Muted, "Server:    "),
        StyledSegment::role(Role::Muted, text(&server.to_string_lossy())),
    ];
    if let Some(remote) = remote {
        let destination = remote.destination.as_deref().unwrap_or("remote");
        server_line.push(StyledSegment::plain(" "));
        server_line.push(StyledSegment::role(
            Role::Muted,
            format!("({})", text(destination)),
        ));
    }
    lines.push(server_line);

    let FullStatusOutput::Managed(full) = status else {
        return lines;
    };
    lines.push(vec![
        StyledSegment::role(Role::Muted, "Run ID:    "),
        StyledSegment::role(Role::Muted, text(&full.snapshot.reference.run_id)),
    ]);

    let mut origin_line = vec![StyledSegment::role(Role::Muted, "Origin:    ")];
    match &full.snapshot.origin {
        LaunchOrigin::Direct => origin_line.push(StyledSegment::role(Role::Muted, "direct")),
        LaunchOrigin::Cluster { parent, route, .. } => {
            origin_line.push(StyledSegment::role(Role::Normal, "cluster"));
            push_sep(&mut origin_line);
            origin_line.push(StyledSegment::role(Role::Normal, text(route)));
            origin_line.push(StyledSegment::plain(" "));
            origin_line.push(StyledSegment::role(
                Role::Muted,
                format!("({})", text(&parent.to_string_lossy())),
            ));
        }
    }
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
            let channel = match actual {
                Channel::Rcon => "rcon",
                Channel::Stdin => "stdin",
            };
            let policy = match communication {
                Communication::Auto => "auto",
                Communication::Rcon => "rcon",
                Communication::Stdin => "stdin",
            };
            lines.push(vec![
                StyledSegment::role(Role::Muted, "Channel:   "),
                StyledSegment::role(Role::Normal, format!("{channel} (policy: {policy})")),
            ]);
        }
        lines.push(vec![
            StyledSegment::role(Role::Muted, "Listeners: "),
            StyledSegment::role(Role::Normal, live.listeners.to_string()),
        ]);
    }
    lines
}

fn write_console(
    output: &mut impl Write,
    status: &FullStatusOutput,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    write_styled_lines(
        &mut ConsoleWriter::new(output),
        &OutputStyle::new(),
        &styled_lines(status, remote),
    )
}

const fn state_role(state: &State) -> Role {
    match state {
        State::Running { .. } => Role::Success,
        State::Stopping { .. } | State::Restarting { .. } => Role::Warning,
        State::Killing => Role::Danger,
        State::Exited {
            reason: ExitReason::Exited,
        } => Role::Muted,
        State::Exited { .. } => Role::Danger,
    }
}

fn push_sep(line: &mut StyledLine) {
    line.push(StyledSegment::plain(" "));
    line.push(StyledSegment::role(Role::Muted, "·"));
    line.push(StyledSegment::plain(" "));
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
    let mut process_line = vec![
        StyledSegment::role(Role::Muted, "Process:   "),
        StyledSegment::role(Role::Important, format!("PID {}", process.pid)),
    ];
    push_sep(&mut process_line);
    process_line.push(StyledSegment::role(
        Role::Normal,
        format!("up {}", uptime(process.uptime_ms)),
    ));
    lines.push(process_line);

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
                    format!("{} ({})", planned.port, server_port_source(planned.source)),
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
            rcon_line.push(StyledSegment::role(Role::Normal, text(&endpoint(host, *port))));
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
