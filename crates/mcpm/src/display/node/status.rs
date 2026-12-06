//! Console and fixed-column TSV presentation of Velocity node status.

use std::{
    borrow::Cow,
    io::{self, Write},
};

use kacco::operations::shim::{
    ExitReason, FullStatusOutput, FullStatusSnapshot, LiveEndpoints, LiveProcessStatus,
    NetworkStatus, NodeObservedEndpoints, NodePortSource, NodeStage, PlannedPort, RuntimeState,
    State,
};

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text, tsv},
        workspace::{exit_label, format_exit, listening, node_port_source, sockets, uptime},
    },
    server::RemoteInfo,
    terminal,
};

const HEADERS: &str = "state\tproxy_status\trun_id\tpid\tuptime_ms\tplanned_port\tport_source\tproxy_listen\tjava_listen\tlisteners\texit_kind\texit_detail";

/// Writes a Velocity node status snapshot in Console or Raw TSV mode.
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
    let mut output = ConsoleWriter::new(output);
    let velocity = style.loader("velocity", "Velocity");

    let node_path = match status {
        FullStatusOutput::NoManagedRun { server, .. } => {
            writeln!(output, "{velocity} {sep} {}", style.muted("No managed run"))?;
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
            write!(output, "{velocity} {sep} {title}")?;
            match state {
                State::Running {
                    runtime: RuntimeState::Node { stage },
                }
                | State::Stopping {
                    runtime: RuntimeState::Node { stage },
                } => {
                    let proxy = match stage {
                        NodeStage::Starting => style.muted("Starting"),
                        NodeStage::Done => style.normal("Done"),
                        NodeStage::Stopping => style.normal("Stopping"),
                        NodeStage::Exited => style.normal("Exited"),
                    };
                    write!(output, " {sep} {proxy}")?;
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
                    write!(output, " {sep} {}", style.normal(exit_label(reason)))?;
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
        style.muted("Node:       "),
        style.muted(text(&node_path.to_string_lossy()))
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
        style.muted("Run ID:     "),
        style.muted(text(&full.snapshot.reference.run_id))
    )?;

    if let Some(live) = &full.live {
        if let Some(process) = &live.process {
            write_process(&mut output, &style, &sep, process)?;
        }
        writeln!(
            output,
            "{}{}",
            style.muted("Channel:    "),
            style.normal("stdin")
        )?;
        writeln!(
            output,
            "{}{}",
            style.muted("Listeners:  "),
            style.normal(live.listeners)
        )?;
    }
    Ok(())
}

fn write_process(
    output: &mut ConsoleWriter<'_>,
    style: &OutputStyle,
    sep: &str,
    process: &LiveProcessStatus,
) -> io::Result<()> {
    writeln!(
        output,
        "{}{} {sep} {}",
        style.muted("Process:    "),
        style.important(format_args!("PID {}", process.pid)),
        style.normal(format_args!("up {}", uptime(process.uptime_ms)))
    )?;
    let LiveEndpoints::Node {
        proxy_port,
        network,
    } = &process.endpoints
    else {
        return Ok(());
    };
    let planned = proxy_port.map_or_else(
        || style.muted("unknown"),
        |planned| {
            style.normal(format_args!(
                "{} ({})",
                planned.port,
                node_port_source(planned.source)
            ))
        },
    );
    write!(output, "{}{planned}", style.muted("Proxy port: "))?;
    match network {
        NetworkStatus::Observed { .. } if proxy_port.is_none() => {}
        NetworkStatus::Observed {
            endpoints: NodeObservedEndpoints { proxy_listen },
            ..
        } => {
            write!(output, " {sep} {}", listening(style, proxy_listen))?;
        }
        NetworkStatus::Unavailable => {
            write!(output, " {sep} {}", style.muted("listen unknown"))?;
        }
    }
    writeln!(output)?;
    if let NetworkStatus::Observed { java_listen, .. } = network
        && !java_listen.is_empty()
    {
        writeln!(
            output,
            "{}{}",
            style.muted("Java TCP:   "),
            style.normal(sockets(java_listen, ", "))
        )?;
    }
    Ok(())
}

fn write_raw(output: &mut impl Write, status: &FullStatusOutput, headers: bool) -> io::Result<()> {
    if headers {
        writeln!(output, "{HEADERS}")?;
    }
    let fields = match status {
        FullStatusOutput::NoManagedRun { .. } => {
            let mut fields = [const { Cow::Borrowed("") }; 12];
            fields[0] = "no_managed_run".into();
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

fn raw_fields(full: &FullStatusSnapshot) -> [Cow<'_, str>; 12] {
    let snapshot = &full.snapshot;
    let (state, proxy_status, exit_kind, exit_detail): (&str, &str, &str, Cow<'_, str>) =
        match &snapshot.state {
            State::Running { runtime } | State::Stopping { runtime } => {
                let state = if matches!(snapshot.state, State::Running { .. }) {
                    "running"
                } else {
                    "stopping"
                };
                let proxy = match runtime.node_stage() {
                    Some(NodeStage::Starting) => "starting",
                    Some(NodeStage::Done) => "done",
                    Some(NodeStage::Stopping) => "stopping",
                    Some(NodeStage::Exited) => "exited",
                    None => "",
                };
                (state, proxy, "", Cow::Borrowed(""))
            }
            State::Killing => ("killing", "", "", Cow::Borrowed("")),
            State::Restarting {
                previous_exit,
                rule,
                attempt,
                delay_ms,
                remaining_ms,
            } => (
                "restarting",
                "",
                raw_exit_kind(previous_exit),
                format!(
                    "previous_exit={};rule={rule};attempt={attempt};delay_ms={delay_ms};remaining_ms={remaining_ms}",
                    format_exit(previous_exit)
                )
                .into(),
            ),
            State::Exited { reason } => (
                "exited",
                "",
                raw_exit_kind(reason),
                format_exit(reason).into(),
            ),
        };
    let live = full.live.as_ref();
    let process = live.and_then(|live| live.process.as_ref());
    let (planned, proxy_listen, java_listen): (
        Option<PlannedPort<NodePortSource>>,
        Cow<'_, str>,
        Cow<'_, str>,
    ) = match process.map(|process| &process.endpoints) {
        Some(LiveEndpoints::Node {
            proxy_port,
            network,
        }) => {
            let (proxy_listen, java_listen) = match network {
                NetworkStatus::Observed {
                    endpoints: NodeObservedEndpoints { proxy_listen },
                    java_listen,
                } => (
                    sockets(proxy_listen, ",").to_string().into(),
                    sockets(java_listen, ",").to_string().into(),
                ),
                NetworkStatus::Unavailable => ("".into(), "".into()),
            };
            (*proxy_port, proxy_listen, java_listen)
        }
        _ => (None, "".into(), "".into()),
    };
    [
        state.into(),
        proxy_status.into(),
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
            .map(|planned| node_port_source(planned.source).into())
            .unwrap_or_default(),
        proxy_listen,
        java_listen,
        live.map(|live| live.listeners.to_string().into())
            .unwrap_or_default(),
        exit_kind.into(),
        exit_detail,
    ]
}

const fn raw_exit_kind(reason: &ExitReason) -> &'static str {
    match reason {
        ExitReason::Exited => "exit",
        ExitReason::Crashed { .. } => "crash",
        ExitReason::KilledByKacco { .. } => "killed_by_kacco",
        ExitReason::KilledByUser => "killed_by_user",
    }
}
