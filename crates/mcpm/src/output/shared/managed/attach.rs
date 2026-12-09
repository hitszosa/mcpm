//! Unified output contract for foreground `mcpm [node] launch --json` and `mcpm [node] attach`
//! (`TUI`, `Console`, and 19-variant NDJSON event stream).

use std::io::{self, Write};

use crate::output::{ModeSpec, json as gateway};

/// Supported output modes for `mcpm [node] attach` (`TUI` on TTY, `Console` on non-TTY, explicit
/// `JSON` NDJSON event stream).
pub(crate) const MODE: ModeSpec = ModeSpec::tui_console_json();

/// Stable JSON wire specifications for foreground `launch --json` and `attach --json` NDJSON events.
pub(crate) mod json {
    use crate::output::{
        json::JsonOutput,
        shared::{
            error,
            managed::{cluster, launch, logs, runtime, status},
        },
    };

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Stable NDJSON event stream for foreground `mcpm [node] launch --json` and
        /// `mcpm [node] attach --json` (19 variants).
        #[serde(tag = "event", rename_all = "snake_case")]
        pub(crate) enum AttachEvent {
            LaunchProgress {
                message: String,
                bytes_received: Option<u64>,
                bytes_total: Option<u64>,
            },
            LaunchWarning(launch::json::LaunchWarning),
            ClusterIssue(cluster::json::ClusterIssue),
            LaunchStarting,
            Launched {
                run_id: String,
                domain: String,
                server: String,
                route: Option<String>,
                initial_cursor: u64,
                state: runtime::json::State,
            },
            Focus {
                run_id: String,
                domain: String,
                server: String,
                route: Option<String>,
                channel: Option<String>,
                actual_channel: String,
                state: runtime::json::State,
            },
            HistoryMeta {
                run_id: String,
                history_cursor: u64,
                incremental: bool,
                omitted_lines: usize,
                gap: Option<logs::json::LogGapRange>,
            },
            Log(logs::json::LogEntry),
            LogGap(logs::json::LogGapRange),
            State {
                run_id: String,
                channel: Option<String>,
                actual_channel: String,
                state: runtime::json::State,
            },
            Restarting {
                run_id: String,
                previous_exit: runtime::json::ExitReason,
                rule: String,
                attempt: u32,
                delay_ms: u64,
                remaining_ms: u64,
            },
            RestartStarted {
                run_id: String,
                rule: String,
                attempt: u32,
                delay_ms: u64,
            },
            Command {
                listener_id: String,
                from_other_listener: bool,
                command_id: String,
                command: String,
                status: String,
                channel: String,
                outcome: String,
                output: Option<String>,
                diagnostic: Option<String>,
            },
            CommandGap {
                missed: u64,
            },
            Status {
                label: Option<String>,
                status: status::json::Status,
            },
            Notice {
                source: String,
                message: String,
            },
            Error {
                source: String,
                error: error::json::Error,
            },
            Exit {
                run_id: String,
                domain: String,
                route: Option<String>,
                exit: runtime::json::ExitReason,
            },
            Detached {
                run_id: String,
                domain: String,
                route: Option<String>,
            },
        }
    }

    impl JsonOutput for AttachEvent {}
}

/// Writes one compact [`json::AttachEvent`] line to `out` and flushes immediately.
pub(crate) fn write_event(out: &mut impl Write, event: &json::AttachEvent) -> io::Result<()> {
    gateway::write_event(out, event)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::shared::managed::{cluster, launch, logs, runtime};

    #[test]
    fn attach_event_variants_serialize_with_canonical_tags_and_flat_fields() {
        let warn = json::AttachEvent::LaunchWarning(launch::json::LaunchWarning {
            kind: launch::json::launch_warning::Kind::JvmOverride,
            message: "override".into(),
        });
        let val: serde_json::Value = serde_json::to_value(&warn).unwrap();
        assert_eq!(val["event"], "launch_warning");
        assert_eq!(val["kind"], "jvm_override");
        assert_eq!(val["message"], "override");

        let issue = json::AttachEvent::ClusterIssue(cluster::json::ClusterIssue {
            parent: "/srv/cluster".into(),
            route: "lobby".into(),
            target: Some("/srv/cluster/lobby".into()),
            message: "failed".into(),
        });
        let val: serde_json::Value = serde_json::to_value(&issue).unwrap();
        assert_eq!(val["event"], "cluster_issue");
        assert_eq!(val["route"], "lobby");

        let starting = json::AttachEvent::LaunchStarting;
        let val: serde_json::Value = serde_json::to_value(&starting).unwrap();
        assert_eq!(val, serde_json::json!({ "event": "launch_starting" }));

        let log = json::AttachEvent::Log(logs::json::LogEntry {
            seq: 42,
            source: "stdout".into(),
            text: "hello".into(),
            terminated: true,
        });
        let val: serde_json::Value = serde_json::to_value(&log).unwrap();
        assert_eq!(
            val,
            serde_json::json!({
                "event": "log",
                "seq": 42,
                "source": "stdout",
                "text": "hello",
                "terminated": true,
            })
        );

        let gap = json::AttachEvent::LogGap(logs::json::LogGapRange { from: 10, to: 20 });
        let val: serde_json::Value = serde_json::to_value(&gap).unwrap();
        assert_eq!(
            val,
            serde_json::json!({ "event": "log_gap", "from": 10, "to": 20 })
        );

        let restarting = json::AttachEvent::Restarting {
            run_id: "r1".into(),
            previous_exit: runtime::json::ExitReason {
                kind: runtime::json::exit_reason::Kind::Crashed,
                shell_code: 1,
                exit_code: Some(1),
                signal: None,
                crash_reports: Vec::new(),
            },
            rule: "crash".into(),
            attempt: 1,
            delay_ms: 5000,
            remaining_ms: 4800,
        };
        let val: serde_json::Value = serde_json::to_value(&restarting).unwrap();
        assert_eq!(val["event"], "restarting");
        assert_eq!(val["run_id"], "r1");
        assert_eq!(val["previous_exit"]["kind"], "crashed");
        assert_eq!(val["remaining_ms"], 4800);
    }
}
