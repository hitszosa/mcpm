//! Unified output contract for `mcpmc launch` (`Console` and NDJSON `JSON` only).

// Imports

use std::{
    io::{self, Write},
    process::ExitStatus,
};

use kacco_rich::rich;

use crate::{
    display::{
        rich::line as rich_line,
        style::{OutputStyle, text},
    },
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson, json as gateway, shared::error},
};

/// Supported output modes for `mcpmc launch` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Real-time lifecycle event model for `mcpmc launch` across Console and NDJSON.
pub(crate) enum LaunchEvent<'a> {
    Preparing {
        version: &'a str,
    },
    Started {
        version: &'a str,
        pid: u32,
    },
    Exited {
        version: &'a str,
        pid: u32,
        status: ExitStatus,
    },
    Failed {
        version: &'a str,
        pid: Option<u32>,
        error: &'a error::json::Error,
    },
}

/// Stable NDJSON wire specification for `mcpmc launch --json`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, shared::error};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Single-line NDJSON event emitted in real time by `mcpmc launch --json`.
        pub(crate) struct LaunchEvent {
            event: #[serde(rename_all = "snake_case")] enum {
                Preparing,
                Started,
                Exited,
                Failed,
            },
            version: String,
            pid: Option<u32>,
            exit_code: Option<i32>,
            signal: Option<i32>,
            success: Option<bool>,
            error: Option<error::json::Error>,
        }
    }

    impl JsonOutput for LaunchEvent {}
}

impl ToJson for LaunchEvent<'_> {
    type Spec = json::LaunchEvent;

    fn to_json(&self) -> Self::Spec {
        use json::launch_event::Event;

        match *self {
            Self::Preparing { version } => json::LaunchEvent {
                event: Event::Preparing,
                version: version.to_owned(),
                pid: None,
                exit_code: None,
                signal: None,
                success: None,
                error: None,
            },
            Self::Started { version, pid } => json::LaunchEvent {
                event: Event::Started,
                version: version.to_owned(),
                pid: Some(pid),
                exit_code: None,
                signal: None,
                success: None,
                error: None,
            },
            Self::Exited {
                version,
                pid,
                status,
            } => json::LaunchEvent {
                event: Event::Exited,
                version: version.to_owned(),
                pid: Some(pid),
                exit_code: status.code(),
                signal: exit_signal(status),
                success: Some(status.success()),
                error: None,
            },
            Self::Failed {
                version,
                pid,
                error,
            } => json::LaunchEvent {
                event: Event::Failed,
                version: version.to_owned(),
                pid,
                exit_code: None,
                signal: None,
                success: Some(false),
                error: Some(error.clone()),
            },
        }
    }
}

impl ToConsole for LaunchEvent<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Interactive => write_event_interactive(out, self),
            ConsoleMode::Plain => write_event_plain(out, self),
        }
    }
}

/// Writes one compact NDJSON event line via the single JSON gateway and immediately flushes.
pub(crate) fn write_event(out: &mut impl Write, event: &LaunchEvent<'_>) -> io::Result<()> {
    gateway::write_event(out, &event.to_json())
}

/// Extracts the POSIX termination signal when a child did not exit with a numeric status code.
pub(crate) fn exit_signal(status: ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status.signal()
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        None
    }
}

/// Maps one child `ExitStatus` to its passthrough shell exit code (`128 + signal` on POSIX).
pub(crate) fn passthrough_exit_code(status: ExitStatus) -> Option<u32> {
    if status.success() {
        return None;
    }
    if let Some(code) = status.code() {
        return Some(code as u32);
    }
    if let Some(signal) = exit_signal(status) {
        return Some((128 + signal) as u32);
    }
    Some(1)
}

fn write_event_interactive(out: &mut impl Write, event: &LaunchEvent<'_>) -> io::Result<()> {
    let style = OutputStyle::new();
    let message = match *event {
        LaunchEvent::Preparing { version } => {
            let name = text(version);
            rich!("[Preparing {name}](primary)")
        }
        LaunchEvent::Started { version, pid } => {
            let name = text(version);
            rich!("[Started](success) [{name}](primary)  [PID](muted) [{pid}](important)")
        }
        LaunchEvent::Exited {
            version, status, ..
        } => {
            let name = text(version);
            if status.success() {
                rich!("[Exited](success) [{name}](primary)  [{status}](muted)")
            } else {
                rich!("[Exited](danger) [{name}](primary)  [{status}](muted)")
            }
        }
        // In Console mode, per-version failures are emitted to stderr via diagnostics::error.
        LaunchEvent::Failed { .. } => return Ok(()),
    };
    writeln!(out, "{}", rich_line(&message, &style))?;
    out.flush()
}

fn write_event_plain(out: &mut impl Write, event: &LaunchEvent<'_>) -> io::Result<()> {
    match *event {
        LaunchEvent::Preparing { version } => {
            writeln!(out, "Preparing {}", text(version))?;
        }
        LaunchEvent::Started { version, pid } => {
            writeln!(out, "Started {} pid={pid}", text(version))?;
        }
        LaunchEvent::Exited {
            version, status, ..
        } => {
            let name = text(version);
            if let Some(code) = status.code() {
                writeln!(out, "Exited {name} exit_code={code}")?;
            } else if let Some(signal) = exit_signal(status) {
                writeln!(out, "Exited {name} signal={signal}")?;
            } else {
                writeln!(out, "Exited {name} failed")?;
            }
        }
        // In Console mode, per-version failures are emitted to stderr via diagnostics::error.
        LaunchEvent::Failed { .. } => return Ok(()),
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn status_from_exit(code: i32) -> ExitStatus {
        use std::os::unix::process::ExitStatusExt;
        ExitStatus::from_raw(code << 8)
    }

    #[cfg(unix)]
    fn status_from_signal(signal: i32) -> ExitStatus {
        use std::os::unix::process::ExitStatusExt;
        ExitStatus::from_raw(signal)
    }

    #[cfg(unix)]
    #[test]
    fn ndjson_events_emit_all_seven_keys_and_plain_console_matches_contract() {
        let err = error::json::Error {
            remote: false,
            message: "failed to launch client \"broken\"".to_owned(),
            causes: vec!["missing java".to_owned()],
            branches: Vec::new(),
            tips: Vec::new(),
        };
        let events = [
            LaunchEvent::Preparing { version: "1.21.1" },
            LaunchEvent::Started {
                version: "1.21.1",
                pid: 48210,
            },
            LaunchEvent::Exited {
                version: "1.21.1",
                pid: 48210,
                status: status_from_exit(0),
            },
            LaunchEvent::Exited {
                version: "1.21.1",
                pid: 48210,
                status: status_from_signal(9),
            },
            LaunchEvent::Failed {
                version: "broken",
                pid: None,
                error: &err,
            },
        ];

        let mut ndjson = Vec::new();
        let mut plain = Vec::new();
        for event in &events {
            write_event(&mut ndjson, event).unwrap();
            event.to_console(&mut plain, ConsoleMode::Plain).unwrap();
        }

        let lines: Vec<_> = String::from_utf8(ndjson)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(lines.len(), 5);
        for line in &lines {
            let val: serde_json::Value = serde_json::from_str(line).unwrap();
            let obj = val.as_object().unwrap();
            assert_eq!(obj.len(), 7, "expected 7 fixed keys: {line}");
            for key in [
                "event",
                "version",
                "pid",
                "exit_code",
                "signal",
                "success",
                "error",
            ] {
                assert!(obj.contains_key(key), "missing key {key} in {line}");
            }
        }
        let exited_ok: serde_json::Value = serde_json::from_str(&lines[2]).unwrap();
        assert_eq!(exited_ok["event"], "exited");
        assert_eq!(exited_ok["exit_code"], 0);
        assert!(exited_ok["signal"].is_null());
        assert_eq!(exited_ok["success"], true);

        let exited_sig: serde_json::Value = serde_json::from_str(&lines[3]).unwrap();
        assert!(exited_sig["exit_code"].is_null());
        assert_eq!(exited_sig["signal"], 9);
        assert_eq!(exited_sig["success"], false);

        let failed: serde_json::Value = serde_json::from_str(&lines[4]).unwrap();
        assert_eq!(failed["event"], "failed");
        assert_eq!(failed["success"], false);
        assert_eq!(failed["error"]["message"], "failed to launch client \"broken\"");

        let plain_str = String::from_utf8(plain).unwrap();
        assert!(!plain_str.contains("\x1b["));
        assert_eq!(
            plain_str,
            "Preparing 1.21.1\nStarted 1.21.1 pid=48210\nExited 1.21.1 exit_code=0\nExited 1.21.1 signal=9\n"
        );

        assert_eq!(passthrough_exit_code(status_from_exit(0)), None);
        assert_eq!(passthrough_exit_code(status_from_exit(42)), Some(42));
        assert_eq!(passthrough_exit_code(status_from_signal(9)), Some(137));
    }
}
