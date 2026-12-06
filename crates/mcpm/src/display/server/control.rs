//! Console and Raw TSV presentation for non-interactive lifecycle control commands (`stop`, `kill`, `wait`).

use std::io::{self, Write};

use anyhow::Result;
use kacco::{
    operations::shim::{ExitReason, State},
    workspace::HostDomain,
};

use super::format_exit;
use crate::{
    display::style::{OutputStyle, tsv},
    terminal,
};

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
        let state = if run_id.is_some() { "exited" } else { "no_managed_run" };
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

/// Prints a non-blocking control dispatch confirmation (`--no-wait`).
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

/// Prints a final exited outcome for `stop` or `kill`.
pub(crate) fn write_exited(action: &str, run_id: &str, reason: &ExitReason) -> Result<()> {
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
    let heading = match reason {
        ExitReason::Exited => style.success(action_heading(action)),
        ExitReason::KilledByKacco { .. } => style.warning(action_heading(action)),
        ExitReason::Crashed { .. } | ExitReason::KilledByUser => style.danger(action_heading(action)),
    };
    writeln!(
        stdout,
        "{heading} {} {} {}",
        style.muted("·"),
        style.normal(&detail),
        style.muted(format_args!("(run {run_id})"))
    )?;
    stdout.flush()?;
    Ok(())
}

/// Prints a notice on stderr when `stop --kill-on-timeout` escalates to a force kill.
pub(crate) fn write_escalating_kill(elapsed_secs: f64) -> Result<()> {
    let mut stderr = io::stderr().lock();
    if !terminal::stderr_is_tty() {
        writeln!(
            stderr,
            "stop timed out after {elapsed_secs:.1}s; escalating to force kill"
        )?;
    } else {
        let style = OutputStyle::stderr();
        writeln!(
            stderr,
            "{} {}",
            style.warning("Warning:"),
            style.muted(format_args!(
                "stop timed out after {elapsed_secs:.1}s; escalating to force kill"
            ))
        )?;
    }
    stderr.flush()?;
    Ok(())
}

/// Prints a successful `mcpm wait` completion.
pub(crate) fn write_wait_reached(target: &str, run_id: Option<&str>, state: Option<&State>) -> Result<()> {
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
