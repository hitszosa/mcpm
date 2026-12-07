//! Console, live stderr wait progress, and Raw TSV presentation for non-interactive lifecycle
//! control commands (`stop`, `kill`, `wait`).

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::Result;
use indicatif::ProgressBar;
use kacco::{
    operations::shim::{ExitReason, State, StopOutcome, StopTarget},
    workspace::HostDomain,
};

use super::format_exit;
use crate::{
    display::style::{OutputStyle, text, tsv},
    progress::Progress,
    terminal,
};

/// Live stderr progress list showing servers currently waiting to exit during `mcpm [node] stop`.
#[derive(Default)]
pub(crate) struct StopProgress {
    progress: Option<Progress>,
    rows: Vec<WaitingRow>,
}

impl StopProgress {
    /// Registers an active target that `shim.stop` is waiting to reach `Exited`.
    pub(crate) fn waiting(&mut self, target: &StopTarget) {
        if !terminal::stderr_is_tty() || console::is_dumb() {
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
    pub(crate) fn target_exited(&mut self, path: &std::path::Path, run_id: &str) {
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
    pub(crate) fn escalating_kill(
        &mut self,
        elapsed_secs: f64,
        root_timed_out: bool,
        targets: &[StopTarget],
        cascade_skipped_notice: bool,
    ) -> Result<()> {
        let lines = format_escalation_lines(
            elapsed_secs,
            root_timed_out,
            targets,
            cascade_skipped_notice,
            terminal::stderr_is_tty(),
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

fn format_escalation_lines(
    elapsed_secs: f64,
    root_timed_out: bool,
    targets: &[StopTarget],
    cascade_skipped_notice: bool,
    styled: bool,
) -> Vec<String> {
    let mut lines = Vec::new();
    let style = if styled {
        OutputStyle::stderr()
    } else {
        OutputStyle::plain()
    };

    if root_timed_out || targets.len() <= 1 {
        let target_desc = targets
            .first()
            .map(|target| format_target_inline(target, &style, styled))
            .unwrap_or_default();
        if styled {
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
                "stop timed out after {elapsed_secs:.1}s; escalating to force kill"
            ));
        } else {
            lines.push(format!(
                "stop timed out after {elapsed_secs:.1}s; escalating to force kill for {target_desc}"
            ));
        }
    } else {
        let count = targets.len();
        if styled {
            lines.push(format!(
                "{} {}",
                style.warning("Warning:"),
                style.muted(format_args!(
                    "stop timed out after {elapsed_secs:.1}s; escalating to force kill for {count} subnodes:"
                ))
            ));
        } else {
            lines.push(format!(
                "stop timed out after {elapsed_secs:.1}s; escalating to force kill for {count} subnodes:"
            ));
        }
        for target in targets {
            let desc = format_target_inline(target, &style, styled);
            if styled {
                lines.push(format!("  {} {desc}", style.muted("·")));
            } else {
                lines.push(format!("  - {desc}"));
            }
        }
    }

    if root_timed_out && cascade_skipped_notice {
        let note = "cluster subnodes were not stopped because the Velocity node did not exit gracefully";
        if styled {
            lines.push(format!("  {}", style.muted(note)));
        } else {
            lines.push(format!("  note: {note}"));
        }
    }

    lines
}

fn format_target_inline(target: &StopTarget, style: &OutputStyle, styled: bool) -> String {
    let path = text(&target.path.to_string_lossy());
    let run_id = text(&target.run_id);
    match (target.route.as_deref(), styled) {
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

/// Prints a muted notice on TTY stderr when `Ctrl+C` detaches from `stop` waiting.
pub(crate) fn write_stop_wait_detached() -> Result<()> {
    if !terminal::stderr_is_tty() {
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

/// Renders the final [`StopOutcome`] of `shim.stop` in Console or 4-column Raw TSV mode.
pub(crate) fn write_stop_outcome(outcome: &StopOutcome) -> Result<()> {
    match outcome {
        StopOutcome::AlreadyStopped {
            domain,
            run_id,
            reason,
        } => write_already_stopped(*domain, "already_stopped", run_id.as_deref(), reason.as_ref()),
        StopOutcome::Dispatched {
            run_id,
            cancelled_restart,
            ..
        } => {
            if *cancelled_restart {
                write_dispatched(
                    "cancelled_restart",
                    "exiting",
                    "Cancelled auto-restart",
                    run_id,
                )
            } else {
                write_dispatched("stop_sent", "stopping", "Stop sent", run_id)
            }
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
            let action = if any_killed {
                "killed"
            } else if *cancelled_restart {
                "cancelled_restart"
            } else {
                "stopped"
            };
            write_stop_exited(
                action,
                run_id,
                reason,
                *subnodes_stopped,
                killed_subnodes.len(),
                any_killed,
            )
        }
    }
}

fn write_stop_exited(
    action: &str,
    run_id: &str,
    reason: &ExitReason,
    subnodes_stopped: usize,
    killed_subnodes_count: usize,
    any_killed_on_timeout: bool,
) -> Result<()> {
    let detail = format_exit(reason);
    if !terminal::stdout_is_tty() {
        let mut stdout = io::stdout().lock();
        writeln!(
            stdout,
            "{}\texited\t{}\t{}",
            tsv(action),
            tsv(run_id),
            tsv(&detail)
        )?;
        stdout.flush()?;
        return Ok(());
    }
    let mut stdout = io::stdout().lock();
    let style = OutputStyle::new();
    let heading = if any_killed_on_timeout {
        style.warning(action_heading(action))
    } else {
        match reason {
            ExitReason::Exited => style.success(action_heading(action)),
            ExitReason::KilledByKacco { .. } => style.warning(action_heading(action)),
            ExitReason::Crashed { .. } | ExitReason::KilledByUser => {
                style.danger(action_heading(action))
            }
        }
    };
    write!(
        stdout,
        "{heading} {} {}",
        style.muted("·"),
        style.normal(&detail)
    )?;
    if subnodes_stopped > 0 {
        let noun = if subnodes_stopped == 1 {
            "subnode"
        } else {
            "subnodes"
        };
        if killed_subnodes_count > 0 {
            write!(
                stdout,
                " {} {} {}",
                style.muted("·"),
                style.normal(format_args!("{subnodes_stopped} {noun} stopped")),
                style.warning(format_args!("({killed_subnodes_count} killed on timeout)"))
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
    writeln!(stdout, " {}", style.muted(format_args!("(run {run_id})")))?;
    stdout.flush()?;
    Ok(())
}

/// Prints an idempotent "already stopped / exited" result (`stop` or `kill`).
pub(crate) fn write_already_stopped(
    domain: HostDomain,
    action: &str,
    run_id: Option<&str>,
    reason: Option<&ExitReason>,
) -> Result<()> {
    let detail = reason.map(format_exit).unwrap_or_default();
    if !terminal::stdout_is_tty() {
        let mut stdout = io::stdout().lock();
        let state = if run_id.is_some() {
            "exited"
        } else {
            "no_managed_run"
        };
        writeln!(
            stdout,
            "{}\t{}\t{}\t{}",
            tsv(action),
            tsv(state),
            tsv(run_id.unwrap_or("")),
            tsv(&detail),
        )?;
        stdout.flush()?;
        return Ok(());
    }
    let mut stderr = io::stderr().lock();
    let style = OutputStyle::stderr();
    let subject = match domain {
        HostDomain::Server => "Server",
        HostDomain::Node => "Node",
    };
    if detail.is_empty() {
        writeln!(
            stderr,
            "{}",
            style.muted(format_args!("{subject} is already stopped (no managed run)"))
        )?;
    } else {
        writeln!(
            stderr,
            "{}",
            style.muted(format_args!("{subject} is already stopped ({detail})"))
        )?;
    }
    stderr.flush()?;
    Ok(())
}

/// Prints a non-blocking control dispatch confirmation (`--no-wait` / `--wait none`).
pub(crate) fn write_dispatched(
    action: &str,
    state: &str,
    console_label: &str,
    run_id: &str,
) -> Result<()> {
    if !terminal::stdout_is_tty() {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "{}\t{}\t{}\t", tsv(action), tsv(state), tsv(run_id))?;
        stdout.flush()?;
        return Ok(());
    }
    let mut stdout = io::stdout().lock();
    let style = OutputStyle::new();
    writeln!(
        stdout,
        "{} {}",
        style.normal(console_label),
        style.muted(format_args!("(run {run_id})"))
    )?;
    stdout.flush()?;
    Ok(())
}

/// Prints a final exited outcome for `kill`.
pub(crate) fn write_exited(action: &str, run_id: &str, reason: &ExitReason) -> Result<()> {
    write_stop_exited(action, run_id, reason, 0, 0, false)
}

/// Prints a successful `mcpm wait` completion.
pub(crate) fn write_wait_reached(
    target: &str,
    run_id: Option<&str>,
    state: Option<&State>,
) -> Result<()> {
    let detail = state
        .and_then(State::exit_reason)
        .map(format_exit)
        .unwrap_or_default();
    if !terminal::stdout_is_tty() {
        let mut stdout = io::stdout().lock();
        writeln!(
            stdout,
            "reached\t{}\t{}\t{}",
            tsv(target),
            tsv(run_id.unwrap_or("")),
            tsv(&detail)
        )?;
        stdout.flush()?;
        return Ok(());
    }
    let mut stdout = io::stdout().lock();
    let style = OutputStyle::new();
    write!(
        stdout,
        "{} {}",
        style.success("Reached"),
        style.important(target)
    )?;
    if !detail.is_empty() {
        write!(stdout, " {} {}", style.muted("·"), style.normal(&detail))?;
    }
    if let Some(run_id) = run_id {
        write!(stdout, " {}", style.muted(format_args!("(run {run_id})")))?;
    } else {
        write!(stdout, " {}", style.muted("(no managed run)"))?;
    }
    writeln!(stdout)?;
    stdout.flush()?;
    Ok(())
}

fn action_heading(action: &str) -> &'static str {
    match action {
        "stopped" => "Stopped",
        "cancelled_restart" => "Cancelled auto-restart",
        "killed" => "Killed",
        _ => "Exited",
    }
}
