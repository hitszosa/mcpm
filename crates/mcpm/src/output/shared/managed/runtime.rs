//! Stable JSON specs and wire labels for managed Server and Velocity Node runtime states,
//! stages, port sources, exits, restart countdowns, launch origins, and log cursors.

use chrono::{NaiveDateTime, Timelike};
use kacco::operations::shim::{
    Channel, Communication, CrashReportType, CursorRange, DetectedCrashReport, ExitReason,
    LaunchExit, LaunchOrigin, NodePortSource, NodeStage, RconStatus, RuntimeState,
    ServerPortSource, ServerStage, State,
};
use kacco_lib::local::mc::server::properties::RconEndpointConfig;

use crate::output::{StableLabel, json::ToJson};

/// Stable JSON wire specifications for managed runtime and lifecycle state.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        pub(crate) struct ExitReason {
            kind: #[serde(rename_all = "snake_case")] enum {
                Exited,
                Crashed,
                KilledByKacco,
                KilledByUser,
            },
            shell_code: u32,
            exit_code: Option<u32>,
            signal: Option<i32>,
            crash_reports: [CrashReport {
                path: String,
                "type" as report_type: Option<String>,
                desc: Option<String>,
                time: Option<String>,
                error: Option<String>,
            }],
        }

        pub(crate) struct Origin {
            kind: #[serde(rename_all = "snake_case")] enum {
                Direct,
                Cluster,
            },
            parent: Option<String>,
            parent_run_id: Option<String>,
            route: Option<String>,
        }

        pub(crate) struct Restarting {
            previous_exit: ExitReason,
            rule: String,
            attempt: u32,
            delay_ms: u64,
            remaining_ms: u64,
        }

        pub(crate) struct State {
            state: String,
            stage: Option<String>,
            chunk_progress: Option<u8>,
            rcon_status: Option<String>,
            restarting: Option<Restarting>,
            exit: Option<ExitReason>,
        }

        pub(crate) struct CursorRange {
            oldest: u64,
            latest: u64,
        }
    }

    impl JsonOutput for ExitReason {}
    impl JsonOutput for Origin {}
    impl JsonOutput for State {}
    impl JsonOutput for CursorRange {}
}

impl StableLabel for CrashReportType {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Watchdog => "watchdog",
            Self::Others => "others",
            Self::Unknown => "unknown",
        }
    }
}

impl StableLabel for State {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Running { .. } => "running",
            Self::Stopping { .. } => "stopping",
            Self::Killing => "killing",
            Self::Restarting { .. } => "restarting",
            Self::Exited { .. } => "exited",
        }
    }
}

impl StableLabel for ServerStage {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::StartingOrUnknown => "starting_or_unknown",
            Self::GeneratingChunks(_) => "generating_chunks",
            Self::Done => "done",
            Self::Stopping => "stopping",
            Self::Exited => "exited",
        }
    }
}

impl StableLabel for NodeStage {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Done => "done",
            Self::Stopping => "stopping",
            Self::Exited => "exited",
        }
    }
}

impl StableLabel for RuntimeState {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Server { stage, .. } => stage.stable_label(),
            Self::Node { stage } => stage.stable_label(),
        }
    }
}

impl StableLabel for RconStatus {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::Unknown => "unknown",
            Self::Connected => "connected",
        }
    }
}

impl StableLabel for ServerPortSource {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Argument => "argument",
            Self::Properties => "properties",
        }
    }
}

impl StableLabel for NodePortSource {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Argument => "argument",
            Self::VelocityToml => "velocity.toml",
        }
    }
}

impl StableLabel for Communication {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Rcon => "rcon",
            Self::Stdin => "stdin",
        }
    }
}

impl StableLabel for Channel {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Rcon => "rcon",
            Self::Stdin => "stdin",
        }
    }
}

impl StableLabel for RconEndpointConfig {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Invalid => "invalid",
            Self::Configured { .. } => "configured",
        }
    }
}

impl ToJson for ExitReason {
    type Spec = json::ExitReason;

    fn to_json(&self) -> Self::Spec {
        use json::exit_reason::Kind;

        match self {
            Self::Exited => json::ExitReason {
                kind: Kind::Exited,
                shell_code: 0,
                exit_code: Some(0),
                signal: None,
                crash_reports: Vec::new(),
            },
            Self::Crashed {
                code,
                crash_reports,
            } => json::ExitReason {
                kind: Kind::Crashed,
                shell_code: *code,
                exit_code: Some(*code),
                signal: None,
                crash_reports: crash_reports.iter().map(crash_report_to_json).collect(),
            },
            Self::KilledByKacco { exit } => {
                let (exit_code, signal) = match exit {
                    LaunchExit::Code(code) => (Some(*code), None),
                    LaunchExit::Signal(sig) => (None, Some(*sig)),
                };
                json::ExitReason {
                    kind: Kind::KilledByKacco,
                    shell_code: exit.shell_code(),
                    exit_code,
                    signal,
                    crash_reports: Vec::new(),
                }
            }
            Self::KilledByUser => json::ExitReason {
                kind: Kind::KilledByUser,
                shell_code: self.shell_code(),
                exit_code: None,
                signal: Some(Self::SIGKILL),
                crash_reports: Vec::new(),
            },
        }
    }
}

impl ToJson for LaunchOrigin {
    type Spec = json::Origin;

    fn to_json(&self) -> Self::Spec {
        use json::origin::Kind;

        match self {
            Self::Direct => json::Origin {
                kind: Kind::Direct,
                parent: None,
                parent_run_id: None,
                route: None,
            },
            Self::Cluster {
                parent,
                parent_run_id,
                route,
            } => json::Origin {
                kind: Kind::Cluster,
                parent: Some(parent.to_string_lossy().into_owned()),
                parent_run_id: parent_run_id.clone(),
                route: Some(route.clone()),
            },
        }
    }
}

impl TryFrom<&State> for json::Restarting {
    type Error = ();

    fn try_from(state: &State) -> Result<Self, Self::Error> {
        match state {
            State::Restarting {
                previous_exit,
                rule,
                attempt,
                delay_ms,
                remaining_ms,
            } => Ok(Self {
                previous_exit: previous_exit.to_json(),
                rule: rule.clone(),
                attempt: *attempt,
                delay_ms: *delay_ms,
                remaining_ms: *remaining_ms,
            }),
            _ => Err(()),
        }
    }
}

impl ToJson for State {
    type Spec = json::State;

    fn to_json(&self) -> Self::Spec {
        let runtime = self.runtime();
        let chunk_progress = match runtime {
            Some(RuntimeState::Server {
                stage: ServerStage::GeneratingChunks(progress),
                ..
            }) => Some(progress),
            _ => None,
        };
        json::State {
            state: self.stable_label().to_owned(),
            stage: runtime.map(|rt| rt.stable_label().to_owned()),
            chunk_progress,
            rcon_status: self
                .rcon_status()
                .map(|status| status.stable_label().to_owned()),
            restarting: json::Restarting::try_from(self).ok(),
            exit: self.exit_reason().map(ToJson::to_json),
        }
    }
}

impl ToJson for CursorRange {
    type Spec = json::CursorRange;

    fn to_json(&self) -> Self::Spec {
        json::CursorRange {
            oldest: self.oldest,
            latest: self.latest,
        }
    }
}

fn crash_report_to_json(report: &DetectedCrashReport) -> json::exit_reason::CrashReport {
    match &report.analysis {
        Ok(analysis) => json::exit_reason::CrashReport {
            path: report.path.clone(),
            report_type: Some(analysis.report_type.stable_label().to_owned()),
            desc: analysis.desc.clone(),
            time: analysis.time.map(format_iso_time),
            error: None,
        },
        Err(error) => json::exit_reason::CrashReport {
            path: report.path.clone(),
            report_type: None,
            desc: None,
            time: None,
            error: Some(error.message.clone()),
        },
    }
}

fn format_iso_time(time: NaiveDateTime) -> String {
    if time.nanosecond() == 0 {
        time.format("%Y-%m-%dT%H:%M:%S").to_string()
    } else {
        let frac = format!("{:09}", time.nanosecond());
        let frac = frac.trim_end_matches('0');
        format!("{}.{frac}", time.format("%Y-%m-%dT%H:%M:%S"))
    }
}
