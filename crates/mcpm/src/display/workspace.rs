//! Domain-neutral workspace formatting helpers shared by Server and Node display modules.

use std::{
    borrow::Cow,
    fmt::{self, Display},
    io::{self, Write},
    net::SocketAddr,
};

use kacco::operations::{
    git::{Outcome as GitOutcome, Status as GitStatus},
    info::StartCommand,
    shim::{
        DetectedCrashReport, ExitReason, LaunchExit, LaunchOrigin, NodePortSource,
        ServerPortSource, State,
    },
};
use kacco_rich::{Role, rich};

use crate::{
    display::{
        console::ConsoleWriter,
        rich::block,
        style::{OutputStyle, text},
        styled::{StyledLine, StyledSegment},
    },
    server::RemoteInfo,
    terminal,
};

/// Formats a classified Java termination reason for diagnostics and raw exit notices.
pub(crate) fn format_exit(exit: &ExitReason) -> String {
    match exit {
        ExitReason::KilledByUser => "KilledByUser".into(),
        ExitReason::KilledByKacco {
            exit: LaunchExit::Signal(ExitReason::SIGKILL),
        } => "KilledByKacco(SIGKILL)".into(),
        ExitReason::KilledByKacco { .. } => "KilledByKacco".into(),
        ExitReason::Exited => "EXITED(0)".into(),
        ExitReason::Crashed {
            code,
            crash_reports,
        } => {
            if crash_reports.is_empty() {
                return format!("CRASHED({code})");
            }
            let reports: Vec<String> = crash_reports
                .iter()
                .map(|report| {
                    let path = sanitize_single_line(&report.path);
                    if report.is_watchdog() {
                        format!("watchdog, {path}")
                    } else {
                        path
                    }
                })
                .collect();
            format!("CRASHED({code}, {})", reports.join("; "))
        }
    }
}

/// Human-readable Console summary for a classified process exit reason.
pub(crate) fn exit_label(reason: &ExitReason) -> impl Display + '_ {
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
        ExitReason::KilledByKacco { .. } => {
            write!(f, "Killed by kacco (exit code {})", reason.shell_code())
        }
        ExitReason::KilledByUser => f.write_str("Killed externally"),
    })
}

/// Canonical string label for the source of a planned Minecraft Server listen port.
pub(crate) const fn server_port_source(source: ServerPortSource) -> &'static str {
    match source {
        ServerPortSource::Argument => "argument",
        ServerPortSource::Properties => "properties",
    }
}

/// Canonical string label for the source of a planned Velocity Node listen port.
pub(crate) const fn node_port_source(source: NodePortSource) -> &'static str {
    match source {
        NodePortSource::Argument => "argument",
        NodePortSource::VelocityToml => "velocity.toml",
    }
}

/// Maps a managed shim lifecycle [`State`] to its semantic foreground [`Role`].
pub(crate) const fn state_role(state: &State) -> Role {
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

/// Appends semantic styled segments describing a run's [`LaunchOrigin`] to `line`.
pub(crate) fn push_origin_segments(line: &mut StyledLine, origin: &LaunchOrigin) {
    match origin {
        LaunchOrigin::Direct => line.push(StyledSegment::role(Role::Muted, "direct")),
        LaunchOrigin::Cluster { parent, route, .. } => {
            line.push(StyledSegment::role(Role::Normal, "cluster"));
            line.push(StyledSegment::plain(" "));
            line.push(StyledSegment::role(Role::Muted, "·"));
            line.push(StyledSegment::plain(" "));
            line.push(StyledSegment::role(Role::Normal, text(route)));
            line.push(StyledSegment::plain(" "));
            line.push(StyledSegment::role(
                Role::Muted,
                format!("({})", text(&parent.to_string_lossy())),
            ));
        }
    }
}

/// Formats a run's [`LaunchOrigin`] for Raw TSV status output (before `tsv()` escaping).
pub(crate) fn raw_origin(origin: &LaunchOrigin) -> Cow<'static, str> {
    match origin {
        LaunchOrigin::Direct => Cow::Borrowed("direct"),
        LaunchOrigin::Cluster {
            parent,
            parent_run_id: Some(parent_run_id),
            route,
        } => Cow::Owned(format!(
            "cluster:{route}@{}#{parent_run_id}",
            parent.to_string_lossy()
        )),
        LaunchOrigin::Cluster {
            parent,
            parent_run_id: None,
            route,
        } => Cow::Owned(format!("cluster:{route}@{}", parent.to_string_lossy())),
    }
}

/// Formats sorted TCP listener addresses joined by `separator`.
pub(crate) fn sockets<'a>(addresses: &'a [SocketAddr], separator: &'a str) -> impl Display + 'a {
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

/// Formats a process uptime duration in milliseconds as `Xs`, `Xm Ys`, or `Xh Ym Zs`.
pub(crate) fn uptime(ms: u64) -> impl Display {
    let seconds = ms / 1000;
    let (h, m, s) = (seconds / 3600, (seconds / 60) % 60, seconds % 60);
    fmt::from_fn(move |f| match (h, m) {
        (0, 0) => write!(f, "{s}s"),
        (0, _) => write!(f, "{m}m {s}s"),
        _ => write!(f, "{h}h {m}m {s}s"),
    })
}

/// Writes Host-side Git initialization results in Console mode; silent in Raw mode.
pub(crate) fn write_git(output: &mut impl Write, outcome: Option<&GitOutcome>) -> io::Result<()> {
    if !terminal::stdout_is_tty() {
        return Ok(());
    }
    let Some(outcome) = outcome else {
        return Ok(());
    };
    let mut output = ConsoleWriter::new(output);
    let path = &outcome.path;
    let message = match outcome.status {
        GitStatus::Created => rich!("Created Git repository at `{path}`"),
        GitStatus::Existing => {
            rich!("Git repository already exists; skipped initialization for `{path}`")
        }
    };
    block(&mut output, &message, &OutputStyle::new())?;
    writeln!(output)
}

/// Prepends the three tab-separated Remote metadata columns in Raw info snapshots.
pub(crate) fn write_remote_tsv_prefix(
    output: &mut impl Write,
    remote: &RemoteInfo,
) -> io::Result<()> {
    write!(
        output,
        "{}\t{}\t{}\t",
        text(&remote.path),
        text(&remote_ssh(remote)),
        text(remote.executable.as_str()),
    )
}

/// Renders the Remote connection header block above a Console info snapshot.
pub(crate) fn write_remote_console_header(
    output: &mut ConsoleWriter<'_>,
    remote: &RemoteInfo,
    style: &OutputStyle,
) -> io::Result<()> {
    for (label, value) in [
        ("Remote path: ", text(&remote.path)),
        ("Remote SSH: ", text(&remote_ssh(remote))),
        ("Remote daemon: ", text(remote.executable.as_str())),
    ] {
        writeln!(output, "{}{}", style.muted(label), style.muted(value))?;
    }
    let separator = "─".repeat(32.min(textwrap::termwidth().saturating_sub(1)));
    writeln!(output, "\n{}\n", style.muted(separator))
}

/// Formats a Host-generated [`StartCommand`] into a platform-quoted command line.
pub(crate) fn full_command(start: &StartCommand) -> String {
    std::iter::once(&start.executable)
        .chain(start.arguments.iter())
        .map(|arg| {
            text(&if start.windows {
                windows_quote(arg)
            } else {
                shlex::try_quote(arg)
                    .map(|value| value.into_owned())
                    .unwrap_or_else(|_| format!("{arg:?}"))
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Truncates a formatted startup command to fit `width` display columns with a `(+N)` suffix.
pub(crate) fn truncate_command(command: &str, width: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    let chars: Vec<_> = command.chars().collect();
    if chars
        .iter()
        .map(|ch| ch.width().unwrap_or(0))
        .sum::<usize>()
        <= width
    {
        return command.into();
    }
    let mut used = 0;
    let mut best = 0;
    for (index, ch) in chars.iter().enumerate() {
        used += ch.width().unwrap_or(0);
        let suffix = format!(" (+{})", chars.len() - index - 1);
        if used + suffix.len() <= width {
            best = index + 1;
        }
        if used > width {
            break;
        }
    }
    let suffix = format!("(+{})", chars.len() - best);
    if best == 0 {
        return if suffix.len() <= width {
            suffix
        } else {
            String::new()
        };
    }
    format!("{} {suffix}", chars[..best].iter().collect::<String>())
}

fn remote_ssh(remote: &RemoteInfo) -> String {
    let command = mask_ssh_command(&remote.ssh);
    match remote.destination.as_deref() {
        Some(destination) => format!("{destination} (full command: {command})"),
        None => command,
    }
}

/// Reveal at most three characters at either end, always hiding the middle.
fn mask_ssh_command(command: &str) -> String {
    let chars: Vec<_> = command.chars().collect();
    let visible = 3.min(chars.len().saturating_sub(1) / 2);
    format!(
        "{}***{}",
        chars[..visible].iter().collect::<String>(),
        chars[chars.len() - visible..].iter().collect::<String>(),
    )
}

fn windows_quote(value: &str) -> String {
    if !value.is_empty() && !value.contains(|ch: char| ch.is_whitespace() || ch == '"') {
        return value.into();
    }
    let mut result = String::from("\"");
    let mut slashes = 0;
    for ch in value.chars() {
        if ch == '\\' {
            slashes += 1;
            continue;
        }
        result.extend(std::iter::repeat_n(
            '\\',
            if ch == '"' { slashes * 2 + 1 } else { slashes },
        ));
        slashes = 0;
        result.push(ch);
    }
    result.extend(std::iter::repeat_n('\\', slashes * 2));
    result.push('"');
    result
}

fn sanitize_single_line(value: &str) -> String {
    kacco_lib::local::managed::log::strip_ansi(value)
        .chars()
        .filter(|ch| !ch.is_control())
        .collect()
}
