//! Unified output contract and live stderr wait progress for `mcpm [node] stop` (`Console` and `JSON`).

use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::Result;
use indicatif::ProgressBar;
use kacco::{
    operations::shim::{StopOutcome, StopTarget},
    workspace::HostDomain,
};

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{
        self, ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson,
        shared::workspace::{domain_subject, exit_label, format_exit, style_for_exit},
    },
    progress::Progress,
};

/// Supported output modes for `mcpm [node] stop` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mcpm [node] stop` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) outcome: &'a StopOutcome,
}

/// Stable JSON wire specifications for `mcpm [node] stop --json`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, shared::managed::runtime};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm [node] stop --json`.
        pub(crate) struct Stop {
            action: #[serde(rename_all = "snake_case")] enum {
                AlreadyStopped,
                CancelledRestart,
                StopSent,
                Killed,
                Stopped,
            },
            state: #[serde(rename_all = "snake_case")] enum {
                Exited,
                NoManagedRun,
                Exiting,
                Stopping,
            },
            domain: String,
            run_id: Option<String>,
            cancelled_restart: bool,
            root_killed_on_timeout: bool,
            subnodes_stopped: usize,
            killed_subnodes: [KilledSubnode {
                path: String,
                run_id: String,
                domain: String,
                route: Option<String>,
            }],
            exit: Option<runtime::json::ExitReason>,
        }
    }

    impl JsonOutput for Stop {}
}

impl ToJson for Output<'_> {
    type Spec = json::Stop;

    fn to_json(&self) -> Self::Spec {
        use json::stop::{Action, KilledSubnode, State};

        match self.outcome {
            StopOutcome::AlreadyStopped {
                domain,
                run_id,
                reason,
            } => json::Stop {
                action: Action::AlreadyStopped,
                state: if run_id.is_some() {
                    State::Exited
                } else {
                    State::NoManagedRun
                },
                domain: domain.stable_label().to_owned(),
                run_id: run_id.clone(),
                cancelled_restart: false,
                root_killed_on_timeout: false,
                subnodes_stopped: 0,
                killed_subnodes: Vec::new(),
                exit: reason.as_ref().map(ToJson::to_json),
            },
            StopOutcome::Dispatched {
                domain,
                run_id,
                cancelled_restart,
            } => json::Stop {
                action: if *cancelled_restart {
                    Action::CancelledRestart
                } else {
                    Action::StopSent
                },
                state: if *cancelled_restart {
                    State::Exiting
                } else {
                    State::Stopping
                },
                domain: domain.stable_label().to_owned(),
                run_id: Some(run_id.clone()),
                cancelled_restart: *cancelled_restart,
                root_killed_on_timeout: false,
                subnodes_stopped: 0,
                killed_subnodes: Vec::new(),
                exit: None,
            },
            StopOutcome::Exited {
                domain,
                run_id,
                reason,
                cancelled_restart,
                root_killed_on_timeout,
                subnodes_stopped,
                killed_subnodes,
            } => {
                let any_killed = *root_killed_on_timeout || !killed_subnodes.is_empty();
                let action = if any_killed {
                    Action::Killed
                } else if *cancelled_restart {
                    Action::CancelledRestart
                } else {
                    Action::Stopped
                };
                json::Stop {
                    action,
                    state: State::Exited,
                    domain: domain.stable_label().to_owned(),
                    run_id: Some(run_id.clone()),
                    cancelled_restart: *cancelled_restart,
                    root_killed_on_timeout: *root_killed_on_timeout,
                    subnodes_stopped: *subnodes_stopped,
                    killed_subnodes: killed_subnodes
                        .iter()
                        .map(|target| KilledSubnode {
                            path: target.path.to_string_lossy().into_owned(),
                            run_id: target.run_id.clone(),
                            domain: target.domain.stable_label().to_owned(),
                            route: target.route.clone(),
                        })
                        .collect(),
                    exit: Some(reason.to_json()),
                }
            }
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Interactive => write_interactive(out, self.outcome),
            ConsoleMode::Plain => write_plain(out, self.outcome),
        }
    }
}

/// Live stderr progress list showing servers currently waiting to exit during `mcpm [node] stop`.
#[derive(Default)]
pub(crate) struct StopProgress {
    progress: Option<Progress>,
    rows: Vec<WaitingRow>,
}

impl StopProgress {
    /// Registers an active target that `shim.stop` is waiting to reach `Exited`.
    pub(crate) fn waiting(&mut self, target: &StopTarget) {
        if !output::progress_enabled() {
            return;
        }
        if self
            .rows
            .iter()
            .any(|row| row.path == target.path && row.run_id == target.run_id)
        {
            return;
        }

        let is_subnode = target.route.is_some();
        let bar = if is_subnode {
            let progress = self
                .progress
                .get_or_insert_with(|| Progress::new("Stopping...", "Stopping"));
            let line = progress.add_line();
            let style = OutputStyle::stderr();
            let route = target.route.as_deref().unwrap_or("");
            line.set_message(format!(
                "  {} {} {}",
                style.muted("·"),
                style.important(text(route)),
                style.muted(text(&target.path.to_string_lossy())),
            ));
            Some(line)
        } else {
            None
        };

        self.rows.push(WaitingRow {
            path: target.path.clone(),
            run_id: target.run_id.clone(),
            domain: target.domain,
            is_subnode,
            bar,
        });
        self.refresh_headline();
    }

    /// Removes a target that has reached `Exited` from the live waiting list.
    pub(crate) fn target_exited(&mut self, path: &Path, run_id: &str) {
        let Some(index) = self
            .rows
            .iter()
            .position(|row| row.path == path && row.run_id == run_id)
        else {
            return;
        };
        let removed = self.rows.remove(index);
        if let (Some(progress), Some(bar)) = (&self.progress, &removed.bar) {
            progress.remove_line(bar);
        }
        if !self.rows.is_empty() {
            self.refresh_headline();
        }
    }

    /// Emits a timeout escalation warning listing targets that did not exit before `--timeout`.
    ///
    /// Suppressed in JSON mode (the escalation result is encoded in `root_killed_on_timeout` and
    /// `killed_subnodes` on stdout).
    pub(crate) fn escalating_kill(
        &mut self,
        elapsed_secs: f64,
        root_timed_out: bool,
        targets: &[StopTarget],
        cascade_skipped_notice: bool,
    ) -> Result<()> {
        if output::is_json_mode() {
            return Ok(());
        }
        let interactive = output::stderr_console_mode() == ConsoleMode::Interactive;
        let lines = format_escalation_lines(
            elapsed_secs,
            root_timed_out,
            targets,
            cascade_skipped_notice,
            interactive,
        );
        if let Some(progress) = &self.progress {
            for line in lines {
                progress.println(&line);
            }
            return Ok(());
        }
        let mut stderr = io::stderr().lock();
        for line in lines {
            writeln!(stderr, "{line}")?;
        }
        stderr.flush()?;
        Ok(())
    }

    fn refresh_headline(&mut self) {
        let subnode_count = self.rows.iter().filter(|row| row.is_subnode).count();
        let headline = if subnode_count > 0 {
            let noun = if subnode_count == 1 {
                "subnode"
            } else {
                "subnodes"
            };
            format!("Waiting for {subnode_count} {noun} to exit...")
        } else if let Some(root) = self.rows.first() {
            let style = OutputStyle::stderr();
            format!(
                "Waiting for {} to exit {}",
                root.domain.short_name(),
                style.muted(format_args!("({})", text(&root.path.to_string_lossy())))
            )
        } else {
            return;
        };
        match &self.progress {
            Some(progress) => progress.phase(&headline),
            None => self.progress = Some(Progress::new(&headline, "Stopping")),
        }
    }
}

impl Drop for StopProgress {
    fn drop(&mut self) {
        if let Some(progress) = &self.progress {
            for row in self.rows.drain(..) {
                if let Some(bar) = row.bar {
                    progress.remove_line(&bar);
                }
            }
        }
    }
}

struct WaitingRow {
    path: PathBuf,
    run_id: String,
    domain: HostDomain,
    is_subnode: bool,
    bar: Option<ProgressBar>,
}

/// Prints a muted notice on interactive TTY stderr when `Ctrl+C` detaches from `stop` waiting.
pub(crate) fn write_stop_wait_detached() -> Result<()> {
    if output::is_json_mode() || output::stderr_console_mode() != ConsoleMode::Interactive {
        return Ok(());
    }
    let mut stderr = io::stderr().lock();
    let style = OutputStyle::stderr();
    writeln!(
        stderr,
        "{}",
        style.muted("Stopped waiting; shutdown continues in background")
    )?;
    stderr.flush()?;
    Ok(())
}

fn format_escalation_lines(
    elapsed_secs: f64,
    root_timed_out: bool,
    targets: &[StopTarget],
    cascade_skipped_notice: bool,
    interactive: bool,
) -> Vec<String> {
    let mut lines = Vec::new();
    let style = if interactive {
        OutputStyle::stderr()
    } else {
        OutputStyle::plain()
    };

    if root_timed_out || targets.len() <= 1 {
        let target_desc = targets
            .first()
            .map(|target| format_target_inline(target, &style, interactive))
            .unwrap_or_default();
        if interactive {
            if target_desc.is_empty() {
                lines.push(format!(
                    "{} {}",
                    style.warning("Warning:"),
                    style.muted(format_args!(
                        "stop timed out after {elapsed_secs:.1}s; escalating to force kill"
                    ))
                ));
            } else {
                lines.push(format!(
                    "{} {} {target_desc}",
                    style.warning("Warning:"),
                    style.muted(format_args!(
                        "stop timed out after {elapsed_secs:.1}s; escalating to force kill for"
                    ))
                ));
            }
        } else if target_desc.is_empty() {
            lines.push(format!(
                "warning: stop timed out after {elapsed_secs:.1}s; escalating to force kill"
            ));
        } else {
            lines.push(format!(
                "warning: stop timed out after {elapsed_secs:.1}s; escalating to force kill for {target_desc}"
            ));
        }
    } else {
        let count = targets.len();
        if interactive {
            lines.push(format!(
                "{} {}",
                style.warning("Warning:"),
                style.muted(format_args!(
                    "stop timed out after {elapsed_secs:.1}s; escalating to force kill for {count} subnodes:"
                ))
            ));
        } else {
            lines.push(format!(
                "warning: stop timed out after {elapsed_secs:.1}s; escalating to force kill for {count} subnodes:"
            ));
        }
        for target in targets {
            let desc = format_target_inline(target, &style, interactive);
            if interactive {
                lines.push(format!("  {} {desc}", style.muted("·")));
            } else {
                lines.push(format!("  - {desc}"));
            }
        }
    }

    if root_timed_out && cascade_skipped_notice {
        let note = "cluster subnodes were not stopped because the Velocity node did not exit gracefully";
        if interactive {
            lines.push(format!("  {}", style.muted(note)));
        } else {
            lines.push(format!("  note: {note}"));
        }
    }

    lines
}

fn format_target_inline(target: &StopTarget, style: &OutputStyle, interactive: bool) -> String {
    let path = text(&target.path.to_string_lossy());
    let run_id = text(&target.run_id);
    match (target.route.as_deref(), interactive) {
        (Some(route), true) => format!(
            "{} {}",
            style.important(text(route)),
            style.muted(format_args!("({path}, run {run_id})"))
        ),
        (Some(route), false) => format!("{} ({path}, run {run_id})", text(route)),
        (None, true) => format!(
            "{} {}",
            style.normal(&path),
            style.muted(format_args!("(run {run_id})"))
        ),
        (None, false) => format!("{path} (run {run_id})"),
    }
}

fn write_interactive(out: &mut impl Write, outcome: &StopOutcome) -> io::Result<()> {
    let style = OutputStyle::new();
    let mut stdout = ConsoleWriter::new(out);
    match outcome {
        StopOutcome::AlreadyStopped {
            domain, reason, ..
        } => {
            let subject = domain_subject(*domain);
            match reason {
                Some(reason) => writeln!(
                    stdout,
                    "{}",
                    style.muted(format_args!(
                        "{subject} is already stopped ({})",
                        exit_label(reason)
                    ))
                ),
                None => writeln!(
                    stdout,
                    "{}",
                    style.muted(format_args!("{subject} is already stopped (no managed run)"))
                ),
            }
        }
        StopOutcome::Dispatched {
            run_id,
            cancelled_restart,
            ..
        } => {
            let label = if *cancelled_restart {
                "Cancelled auto-restart"
            } else {
                "Stop sent"
            };
            writeln!(
                stdout,
                "{} {}",
                style.normal(label),
                style.muted(format_args!("(run {})", text(run_id)))
            )
        }
        StopOutcome::Exited {
            run_id,
            reason,
            cancelled_restart,
            root_killed_on_timeout,
            subnodes_stopped,
            killed_subnodes,
            ..
        } => {
            let any_killed = *root_killed_on_timeout || !killed_subnodes.is_empty();
            let heading = if any_killed {
                style.warning("Killed")
            } else if *cancelled_restart {
                style_for_exit(&style, "Cancelled auto-restart", reason)
            } else {
                style_for_exit(&style, "Stopped", reason)
            };
            write!(
                stdout,
                "{heading} {} {}",
                style.muted("·"),
                style.normal(exit_label(reason))
            )?;
            if *subnodes_stopped > 0 {
                let noun = if *subnodes_stopped == 1 {
                    "subnode"
                } else {
                    "subnodes"
                };
                if !killed_subnodes.is_empty() {
                    write!(
                        stdout,
                        " {} {} {}",
                        style.muted("·"),
                        style.normal(format_args!("{subnodes_stopped} {noun} stopped")),
                        style.warning(format_args!(
                            "({} killed on timeout)",
                            killed_subnodes.len()
                        ))
                    )?;
                } else {
                    write!(
                        stdout,
                        " {} {}",
                        style.muted("·"),
                        style.normal(format_args!("{subnodes_stopped} {noun} stopped"))
                    )?;
                }
            }
            writeln!(stdout, " {}", style.muted(format_args!("(run {})", text(run_id))))
        }
    }
}

fn write_plain(out: &mut impl Write, outcome: &StopOutcome) -> io::Result<()> {
    let mut stdout = ConsoleWriter::new(out);
    match outcome {
        StopOutcome::AlreadyStopped {
            domain,
            run_id,
            reason,
        } => {
            let state = if run_id.is_some() {
                "exited"
            } else {
                "no_managed_run"
            };
            write!(
                stdout,
                "Already stopped (domain={}, state={state}",
                domain.stable_label()
            )?;
            if let Some(reason) = reason {
                write!(stdout, ", exit={}", format_exit(reason))?;
            }
            if let Some(run_id) = run_id {
                write!(stdout, ", run_id={}", text(run_id))?;
            }
            writeln!(stdout, ")")
        }
        StopOutcome::Dispatched {
            domain,
            run_id,
            cancelled_restart,
        } => {
            let (label, state) = if *cancelled_restart {
                ("Cancelled auto-restart", "exiting")
            } else {
                ("Stop sent", "stopping")
            };
            writeln!(
                stdout,
                "{label} (domain={}, state={state}, run_id={})",
                domain.stable_label(),
                text(run_id)
            )
        }
        StopOutcome::Exited {
            domain,
            run_id,
            reason,
            cancelled_restart,
            root_killed_on_timeout,
            subnodes_stopped,
            killed_subnodes,
        } => {
            let any_killed = *root_killed_on_timeout || !killed_subnodes.is_empty();
            let heading = if any_killed {
                "Killed"
            } else if *cancelled_restart {
                "Cancelled auto-restart"
            } else {
                "Stopped"
            };
            write!(
                stdout,
                "{heading} {} (exit={}",
                domain.stable_label(),
                format_exit(reason)
            )?;
            if *root_killed_on_timeout {
                write!(stdout, ", root_killed_on_timeout=true")?;
            }
            if *subnodes_stopped > 0 {
                write!(stdout, ", subnodes_stopped={subnodes_stopped}")?;
            }
            if !killed_subnodes.is_empty() {
                write!(stdout, ", killed_subnodes={}", killed_subnodes.len())?;
            }
            writeln!(stdout, ", run_id={})", text(run_id))?;
            for target in killed_subnodes {
                if let Some(route) = target.route.as_deref() {
                    writeln!(
                        stdout,
                        "  killed_subnode: {} {} {} (run_id={})",
                        text(route),
                        target.domain.stable_label(),
                        text(&target.path.to_string_lossy()),
                        text(&target.run_id)
                    )?;
                } else {
                    writeln!(
                        stdout,
                        "  killed_subnode: {} {} (run_id={})",
                        target.domain.stable_label(),
                        text(&target.path.to_string_lossy()),
                        text(&target.run_id)
                    )?;
                }
            }
            Ok(())
        }
    }
}
