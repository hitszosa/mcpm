//! Domain-neutral workspace primitives (`Remote`, `Git`, `StartCommand`) and shared lifecycle
//! formatting helpers reused across Server, Node, Managed, and Config outputs.

use std::{
    fmt::{self, Display},
    io::{self, Write},
    net::SocketAddr,
};

use kacco::{
    operations::{
        git::{Outcome as GitOutcome, Status as GitStatus},
        info::StartCommand,
        shim::{DetectedCrashReport, ExitReason, LaunchExit, LaunchOrigin, State},
    },
    workspace::HostDomain,
};
use kacco_rich::{Role, rich};

use crate::{
    display::{
        console::ConsoleWriter,
        rich::block,
        style::{OutputStyle, text},
        styled::{StyledLine, StyledSegment},
    },
    output::{self, ConsoleMode, StableLabel, ToConsole, json::ToJson},
    server::RemoteInfo,
};

/// Stable JSON wire specifications for domain-neutral workspace primitives.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Sanitized Remote workspace routing metadata (`ssh` never echoes `destination` or raw secrets).
        pub(crate) struct Remote {
            path: String,
            ssh: String,
            destination: Option<String>,
            executable: String,
        }

        /// Git repository setup outcome (`--no-git` yields `None` at the parent struct).
        pub(crate) struct Git {
            status: String,
            path: String,
        }

        /// Platform-aware startup command preview including working directory.
        pub(crate) struct StartCommand {
            directory: String,
            executable: String,
            arguments: [String],
            windows: bool,
        }
    }

    impl JsonOutput for Remote {}
    impl JsonOutput for Git {}
    impl JsonOutput for StartCommand {}
}

impl StableLabel for HostDomain {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Node => "node",
        }
    }
}

impl StableLabel for GitStatus {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Existing => "existing",
        }
    }
}

/// Reveals at most three characters at either end of an SSH command, always hiding the middle.
///
/// Single source of truth reused by both [`json::Remote`] and Console remote headers.
pub(crate) fn mask_ssh_command(command: &str) -> String {
    let chars: Vec<_> = command.chars().collect();
    let visible = 3.min(chars.len().saturating_sub(1) / 2);
    format!(
        "{}***{}",
        chars[..visible].iter().collect::<String>(),
        chars[chars.len() - visible..].iter().collect::<String>(),
    )
}

impl ToJson for RemoteInfo {
    type Spec = json::Remote;

    fn to_json(&self) -> Self::Spec {
        json::Remote {
            path: self.path.clone(),
            ssh: mask_ssh_command(&self.ssh),
            destination: self.destination.clone(),
            executable: self.executable.clone(),
        }
    }
}

impl ToJson for GitOutcome {
    type Spec = json::Git;

    fn to_json(&self) -> Self::Spec {
        json::Git {
            status: self.status.stable_label().to_owned(),
            path: self.path.clone(),
        }
    }
}

impl ToJson for StartCommand {
    type Spec = json::StartCommand;

    fn to_json(&self) -> Self::Spec {
        json::StartCommand {
            directory: self.directory.clone(),
            executable: self.executable.clone(),
            arguments: self.arguments.clone(),
            windows: self.windows,
        }
    }
}

impl ToConsole for GitOutcome {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let mut output = ConsoleWriter::new(out);
        if mode == ConsoleMode::Plain {
            return writeln!(
                output,
                "Git: {} ({})",
                self.status.stable_label(),
                text(&self.path)
            );
        }
        let path = &self.path;
        let message = match self.status {
            GitStatus::Created => rich!("Created Git repository at `{path}`"),
            GitStatus::Existing => {
                rich!("Git repository already exists; skipped initialization for `{path}`")
            }
        };
        block(&mut output, &message, &OutputStyle::new())?;
        writeln!(output)
    }
}

impl ToConsole for RemoteInfo {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let mut output = ConsoleWriter::new(out);
        if mode == ConsoleMode::Plain {
            writeln!(output, "Remote:")?;
            writeln!(output, "  Path: {}", text(&self.path))?;
            let masked = mask_ssh_command(&self.ssh);
            match self.destination.as_deref() {
                Some(destination) => {
                    writeln!(output, "  SSH: {} ({masked})", text(destination))?;
                }
                None => {
                    writeln!(output, "  SSH: {masked}")?;
                }
            }
            return writeln!(output, "  Executable: {}", text(&self.executable));
        }
        let style = OutputStyle::new();
        for (label, value) in [
            ("Remote path: ", text(&self.path)),
            ("Remote SSH: ", text(&remote_ssh(self))),
            ("Remote daemon: ", text(self.executable.as_str())),
        ] {
            writeln!(output, "{}{}", style.muted(label), style.muted(value))?;
        }
        let separator = "─".repeat(32.min(textwrap::termwidth().saturating_sub(1)));
        writeln!(output, "\n{}\n", style.muted(separator))
    }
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

/// Truncates a formatted startup command to fit `width` display columns with a `(+N)` suffix
/// in interactive Console mode; returns the full command untouched in [`ConsoleMode::Plain`].
pub(crate) fn truncate_command(command: &str, width: usize) -> String {
    if output::console_mode() == ConsoleMode::Plain {
        return command.into();
    }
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

/// Styles a terminal control heading (`Stopped`, `Killed`, etc.) according to its [`ExitReason`].
pub(crate) fn style_for_exit(
    style: &OutputStyle,
    label: &'static str,
    reason: &ExitReason,
) -> String {
    match reason {
        ExitReason::Exited => style.success(label),
        ExitReason::KilledByKacco { .. } => style.warning(label),
        ExitReason::Crashed { .. } | ExitReason::KilledByUser => style.danger(label),
    }
}

/// Capitalized domain subject noun for interactive Console lifecycle notices.
pub(crate) const fn domain_subject(domain: HostDomain) -> &'static str {
    match domain {
        HostDomain::Server => "Server",
        HostDomain::Node => "Node",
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

/// Strips ANSI escapes and control characters from a single-line diagnostic or activity field.
pub(crate) fn sanitize_single_line(value: &str) -> String {
    kacco_lib::local::managed::log::strip_ansi(value)
        .chars()
        .filter(|ch| !ch.is_control())
        .collect()
}

/// Formats a masked SSH command summary for interactive Console remote headers.
fn remote_ssh(remote: &RemoteInfo) -> String {
    let command = mask_ssh_command(&remote.ssh);
    match remote.destination.as_deref() {
        Some(destination) => format!("{destination} (full command: {command})"),
        None => command,
    }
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
