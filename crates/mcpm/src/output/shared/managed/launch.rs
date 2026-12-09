//! Unified output contract for `mcpm [node] launch` (foreground `TUI`/`Console`/`JSON` and
//! detached `-D` `Console`/`JSON`), including stderr preparation progress and warning rendering.

use std::{
    borrow::Cow,
    io::{self, Write},
    time::{Duration, Instant},
};

use kacco::operations::shim::{
    ClusterIssue, JvmOptionSource, LaunchWarning, Launched, NodeStage, RuntimeChannel,
    RuntimeState, ServerStage, Snapshot, State,
};
use kacco_rich::{Rich, Role, rich};

use super::cluster::cluster_issue_rich;
use crate::{
    display::{
        console::ConsoleWriter,
        rich::{block, line},
        style::{OutputStyle, text},
    },
    output::{
        self, ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson,
        shared::workspace::state_role,
    },
    progress::Progress,
};

/// Supported output modes for foreground `mcpm [node] launch` (`TUI` on TTY, `Console` on non-TTY,
/// explicit `JSON` NDJSON stream).
pub(crate) const ATTACH_MODE: ModeSpec = ModeSpec::tui_console_json();

/// Supported output modes for detached `mcpm [node] launch -D` (`Console` on TTY and non-TTY;
/// explicit `JSON` single object).
pub(crate) const DETACHED_MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mcpm [node] launch -D` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) launched: &'a Launched,
    pub(crate) waited_snapshot: Option<&'a Snapshot>,
    pub(crate) route: Option<&'a str>,
    pub(crate) waited: Option<&'static str>,
    pub(crate) warnings: &'a [LaunchWarning],
    pub(crate) cluster_issues: &'a [ClusterIssue],
}

/// Stable JSON wire specifications for `mcpm [node] launch -D --json` and shared launch warnings.
pub(crate) mod json {
    use crate::output::{
        json::JsonOutput,
        shared::managed::{cluster, runtime},
    };

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Non-blocking launch preparation warning shared by `launch -D` and foreground `launch --json`.
        pub(crate) struct LaunchWarning {
            kind: #[serde(rename_all = "snake_case")] enum {
                JvmOverride,
                ClusterAuthOverridden,
            },
            message: String,
        }

        /// Top-level JSON object for `mcpm [node] launch -D --json`.
        pub(crate) struct LaunchDetached {
            run_id: String,
            domain: String,
            server: String,
            route: Option<String>,
            initial_cursor: u64,
            cursor: u64,
            waited: Option<String>,
            channel: Option<String>,
            actual_channel: Option<String>,
            state: runtime::json::State,
            warnings: [LaunchWarning],
            cluster_issues: [cluster::json::ClusterIssue],
        }
    }

    impl JsonOutput for LaunchWarning {}
    impl JsonOutput for LaunchDetached {}
}

impl ToJson for LaunchWarning {
    type Spec = json::LaunchWarning;

    fn to_json(&self) -> Self::Spec {
        use json::launch_warning::Kind;

        let kind = match self {
            Self::JvmOverride(_) => Kind::JvmOverride,
            Self::ClusterAuthOverridden { .. } => Kind::ClusterAuthOverridden,
        };
        json::LaunchWarning {
            kind,
            message: format_warning_plain(self),
        }
    }
}

impl ToJson for Output<'_> {
    type Spec = json::LaunchDetached;

    fn to_json(&self) -> Self::Spec {
        let final_state = self
            .waited_snapshot
            .map_or(&self.launched.state, |snap| &snap.state);
        let cursor = self
            .waited_snapshot
            .map_or(self.launched.initial_cursor, |snap| snap.logs.latest);
        let (channel, actual_channel) = match self.waited_snapshot.map(|snap| snap.channel) {
            Some(ch) => {
                let (comm, actual) = channel_labels(ch);
                (comm, Some(actual))
            }
            None => (None, None),
        };
        json::LaunchDetached {
            run_id: self.launched.reference.run_id.clone(),
            domain: self.launched.domain.stable_label().to_owned(),
            server: self.launched.reference.server.to_string_lossy().into_owned(),
            route: self.route.map(str::to_owned),
            initial_cursor: self.launched.initial_cursor,
            cursor,
            waited: self.waited.map(str::to_owned),
            channel,
            actual_channel,
            state: final_state.to_json(),
            warnings: self.warnings.iter().map(ToJson::to_json).collect(),
            cluster_issues: self.cluster_issues.iter().map(ToJson::to_json).collect(),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let final_state = self
            .waited_snapshot
            .map_or(&self.launched.state, |snap| &snap.state);
        let style = mode.style();
        let sep = style.muted("·");
        let subject = self.launched.domain.short_name();
        let state_label = final_state.label();
        let styled_state = match state_role(final_state) {
            Role::Success => style.success(state_label),
            Role::Warning => style.warning(state_label),
            Role::Danger => style.danger(state_label),
            _ => style.muted(state_label),
        };
        write!(
            out,
            "{} {subject} {sep} {styled_state}",
            style.success("Launched")
        )?;
        if let Some(stage) = stage_label(final_state) {
            write!(out, " {sep} {}", style.normal(stage))?;
        }
        if let Some(waited) = self.waited {
            write!(
                out,
                " {sep} {}",
                style.muted(format_args!("waited for {waited}"))
            )?;
        }
        writeln!(
            out,
            " {}",
            style.muted(format_args!(
                "(run {})",
                text(&self.launched.reference.run_id)
            ))
        )
    }
}

/// Stderr preparation progress indicator and warning renderer for Console/TUI launch flows.
#[derive(Default)]
pub(crate) struct LaunchProgress {
    progress: Option<Progress>,
    message: String,
    last_draw: Option<Instant>,
    downloading: bool,
}

impl LaunchProgress {
    pub(crate) fn host_event(&mut self, message: &str, bytes: Option<(u64, Option<u64>)>) {
        let source_changed = self.message != message;
        self.phase(message);
        if let Some((received, total)) = bytes {
            if !self.downloading || source_changed || received == 0 {
                if let Some(progress) = &self.progress {
                    progress.start_bytes(&self.message);
                }
                self.downloading = true;
                self.last_draw = None;
            }
            if self
                .last_draw
                .is_none_or(|last| last.elapsed() >= Duration::from_millis(100))
                || received == 0
                || Some(received) == total
            {
                if let Some(progress) = &self.progress {
                    progress.bytes(received, total);
                }
                self.last_draw = Some(Instant::now());
            }
        } else {
            self.downloading = false;
        }
    }

    pub(crate) fn warning(&mut self, warning: &LaunchWarning) {
        if output::is_json_mode() {
            return;
        }
        if self.progress.is_some() || output::stderr_console_mode() == ConsoleMode::Interactive {
            let rich_msg = format_warning_rich(warning);
            self.emit_rich(&rich_msg);
        } else {
            let mut stderr = io::stderr().lock();
            let _ = writeln!(
                ConsoleWriter::new(&mut stderr),
                "warning: {}",
                text(&format_warning_plain(warning))
            );
        }
    }

    pub(crate) fn cluster_issue(&mut self, issue: &ClusterIssue) {
        if output::is_json_mode() {
            return;
        }
        if self.progress.is_some() || output::stderr_console_mode() == ConsoleMode::Interactive {
            let rich_msg = cluster_issue_rich(issue);
            self.emit_rich(&rich_msg);
        } else {
            let mut stderr = io::stderr().lock();
            let route = text(&issue.route);
            let parent = text(&issue.parent.to_string_lossy());
            let message = text(&issue.message);
            if let Some(target) = &issue.target {
                let target = text(&target.to_string_lossy());
                let _ = writeln!(
                    ConsoleWriter::new(&mut stderr),
                    "cluster warning: route `{route}` ({target}) in {parent}: {message}"
                );
            } else {
                let _ = writeln!(
                    ConsoleWriter::new(&mut stderr),
                    "cluster warning: route `{route}` in {parent}: {message}"
                );
            }
        }
    }

    pub(crate) fn starting(&mut self) {
        self.phase("Starting Java");
    }

    fn emit_rich(&self, message: &Rich) {
        let style = OutputStyle::stderr();
        if let Some(progress) = &self.progress {
            progress.println(&line(message, &style));
        } else {
            let mut stderr = io::stderr().lock();
            let _ = block(&mut ConsoleWriter::new(&mut stderr), message, &style);
        }
    }

    fn phase(&mut self, message: &str) {
        if !output::progress_enabled() || self.message == message {
            return;
        }
        self.message = text(message);
        match &self.progress {
            Some(progress) => progress.phase(&self.message),
            None => self.progress = Some(Progress::new(&self.message, "Preparing launch")),
        }
    }
}

/// Projects [`RuntimeChannel`] into `(channel, actual_channel)` wire labels shared by `launch -D`
/// and `attach --json`.
pub(crate) fn channel_labels(channel: RuntimeChannel) -> (Option<String>, String) {
    match channel {
        RuntimeChannel::Server {
            communication,
            actual,
        } => (
            Some(communication.stable_label().to_owned()),
            actual.stable_label().to_owned(),
        ),
        RuntimeChannel::Node => (None, "stdin".to_owned()),
    }
}

fn jvm_source_label(source: &JvmOptionSource) -> String {
    match source {
        JvmOptionSource::LaunchExtraArguments => "launch.toml jvm.extraArguments".to_owned(),
        JvmOptionSource::ConfStructured { field } => format!("conf.toml {field}"),
        JvmOptionSource::ConfExtraArguments => "conf.toml jvm.extraArguments".to_owned(),
    }
}

fn format_warning_plain(warning: &LaunchWarning) -> String {
    match warning {
        LaunchWarning::JvmOverride(w) => format!(
            "`{}` ({}) appears before `{}` ({}); Java may let the later option take precedence.",
            w.earlier_flag,
            jvm_source_label(&w.earlier_source),
            w.later_flag,
            jvm_source_label(&w.later_source),
        ),
        LaunchWarning::ClusterAuthOverridden {
            route,
            parent_api_url,
        } => format!(
            "explicit `authlib-injector.apiUrl` overrides parent cluster `overrideAuth` ({parent_api_url}) for route `{route}`."
        ),
    }
}

fn format_warning_rich(warning: &LaunchWarning) -> Rich {
    match warning {
        LaunchWarning::JvmOverride(w) => {
            let earlier_flag = text(&w.earlier_flag);
            let earlier_source = text(&jvm_source_label(&w.earlier_source));
            let later_flag = text(&w.later_flag);
            let later_source = text(&jvm_source_label(&w.later_source));
            rich!(
                "[warning:](warning) `{earlier_flag}` ({earlier_source}) appears before `{later_flag}` ({later_source}); Java may let the later option take precedence."
            )
        }
        LaunchWarning::ClusterAuthOverridden {
            route,
            parent_api_url,
        } => {
            let route = text(route);
            let parent_api_url = text(parent_api_url);
            rich!(
                "[warning:](warning) explicit `authlib-injector.apiUrl` overrides parent cluster `overrideAuth` [({parent_api_url})](muted) for route `{route}`."
            )
        }
    }
}

fn stage_label(state: &State) -> Option<Cow<'static, str>> {
    match state {
        State::Running { runtime } | State::Stopping { runtime } => match runtime {
            RuntimeState::Server { stage, .. } => match stage {
                ServerStage::StartingOrUnknown => Some(Cow::Borrowed("Starting")),
                ServerStage::GeneratingChunks(pct) => {
                    Some(Cow::Owned(format!("Generating chunks ({pct}%)")))
                }
                ServerStage::Done => Some(Cow::Borrowed("Done")),
                ServerStage::Stopping => Some(Cow::Borrowed("Stopping")),
                ServerStage::Exited => Some(Cow::Borrowed("Exited")),
            },
            RuntimeState::Node { stage } => match stage {
                NodeStage::Starting => Some(Cow::Borrowed("Starting")),
                NodeStage::Done => Some(Cow::Borrowed("Done")),
                NodeStage::Stopping => Some(Cow::Borrowed("Stopping")),
                NodeStage::Exited => Some(Cow::Borrowed("Exited")),
            },
        },
        State::Killing | State::Restarting { .. } | State::Exited { .. } => None,
    }
}
