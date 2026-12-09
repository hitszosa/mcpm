//! Console (`Interactive` and `Plain`) presentation and reusable semantic status lines for
//! managed Minecraft Server and Velocity Node instances, sharing common process/state helpers.

use std::{
    io::{self, Write},
    num::NonZeroU16,
};

use kacco::operations::shim::{LiveProcessStatus, State};
use kacco_rich::Role;

use crate::{
    display::{
        console::ConsoleWriter,
        style::text,
        styled::{StyledLine, StyledSegment},
    },
    output::shared::workspace::{exit_label, format_exit, uptime},
    server::RemoteInfo,
};

pub(crate) mod node;
pub(crate) mod server;

pub(super) fn push_sep(line: &mut StyledLine) {
    line.push(StyledSegment::plain(" "));
    line.push(StyledSegment::role(Role::Muted, "·"));
    line.push(StyledSegment::plain(" "));
}

pub(super) fn push_remote_suffix(line: &mut StyledLine, remote: Option<&RemoteInfo>) {
    if let Some(remote) = remote {
        let destination = remote.destination.as_deref().unwrap_or("remote");
        line.push(StyledSegment::plain(" "));
        line.push(StyledSegment::role(
            Role::Muted,
            format!("({})", text(destination)),
        ));
    }
}

pub(super) fn push_restarting_or_exited_header(header: &mut StyledLine, state: &State) {
    match state {
        State::Restarting {
            previous_exit,
            rule,
            attempt,
            remaining_ms,
            ..
        } => {
            let seconds = *remaining_ms as f64 / 1000.0;
            let rule = text(rule);
            push_sep(header);
            header.push(StyledSegment::role(
                Role::Important,
                format!("in {seconds:.1}s (rule: {rule}, attempt #{attempt})"),
            ));
            push_sep(header);
            header.push(StyledSegment::role(
                Role::Normal,
                exit_label(previous_exit).to_string(),
            ));
        }
        State::Exited { reason } => {
            push_sep(header);
            header.push(StyledSegment::role(
                Role::Normal,
                exit_label(reason).to_string(),
            ));
        }
        State::Running { .. } | State::Stopping { .. } | State::Killing => {}
    }
}

pub(super) fn push_process_header(
    lines: &mut Vec<StyledLine>,
    label: &'static str,
    process: &LiveProcessStatus,
) {
    let mut process_line = vec![
        StyledSegment::role(Role::Muted, label),
        StyledSegment::role(Role::Important, format!("PID {}", process.pid)),
    ];
    push_sep(&mut process_line);
    process_line.push(StyledSegment::role(
        Role::Normal,
        format!("up {}", uptime(process.uptime_ms)),
    ));
    lines.push(process_line);
}

pub(super) fn write_plain_restarting_or_exited(
    output: &mut ConsoleWriter<'_>,
    state: &State,
) -> io::Result<()> {
    match state {
        State::Restarting {
            previous_exit,
            rule,
            attempt,
            delay_ms,
            remaining_ms,
        } => writeln!(
            output,
            "restarting: remaining={remaining_ms}ms delay={delay_ms}ms rule={} attempt={attempt} previous_exit={}",
            text(rule),
            format_exit(previous_exit)
        ),
        State::Exited { reason } => writeln!(output, "exit: {}", format_exit(reason)),
        State::Running { .. } | State::Stopping { .. } | State::Killing => Ok(()),
    }
}

pub(super) fn write_plain_process_header(
    output: &mut ConsoleWriter<'_>,
    process: &LiveProcessStatus,
) -> io::Result<()> {
    writeln!(output, "pid: {}", process.pid)?;
    writeln!(
        output,
        "uptime: {} ({}ms)",
        uptime(process.uptime_ms),
        process.uptime_ms
    )
}

pub(super) fn write_plain_planned_port(
    output: &mut ConsoleWriter<'_>,
    planned: Option<(NonZeroU16, &'static str)>,
) -> io::Result<()> {
    match planned {
        Some((port, source)) => writeln!(output, "planned_port: {port} ({source})"),
        None => writeln!(output, "planned_port: unknown"),
    }
}
