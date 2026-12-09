//! Unified output contract for `mcpm [node] kill` (`Console` and `JSON`).

use std::{
    io::{self, Write},
    path::Path,
};

use kacco::{operations::shim::ExitReason, workspace::HostDomain};

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{
        ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson,
        shared::workspace::{domain_subject, exit_label, format_exit, style_for_exit},
    },
};

/// Supported output modes for `mcpm [node] kill` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Terminal outcome variants produced by `mcpm [node] kill`.
pub(crate) enum KillOutcome<'a> {
    /// Target already had no managed run or had already reached `Exited`.
    AlreadyExited {
        run_id: Option<&'a str>,
        reason: Option<&'a ExitReason>,
    },
    /// Force-kill was dispatched with `-W`/`--no-wait`.
    Dispatched { run_id: &'a str },
    /// Force-kill completed and the target reached `Exited`.
    Killed {
        run_id: &'a str,
        reason: &'a ExitReason,
    },
}

/// Unified non-interactive output model for `mcpm [node] kill` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) domain: HostDomain,
    pub(crate) server: &'a Path,
    pub(crate) outcome: KillOutcome<'a>,
}

/// Stable JSON wire specifications for `mcpm [node] kill --json`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, shared::managed::runtime};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm [node] kill --json`.
        pub(crate) struct Kill {
            action: #[serde(rename_all = "snake_case")] enum {
                AlreadyExited,
                KillSent,
                Killed,
            },
            state: #[serde(rename_all = "snake_case")] enum {
                Exited,
                NoManagedRun,
                Killing,
            },
            domain: String,
            server: String,
            run_id: Option<String>,
            exit: Option<runtime::json::ExitReason>,
        }
    }

    impl JsonOutput for Kill {}
}

impl ToJson for Output<'_> {
    type Spec = json::Kill;

    fn to_json(&self) -> Self::Spec {
        use json::kill::{Action, State};

        let domain = self.domain.stable_label().to_owned();
        let server = self.server.to_string_lossy().into_owned();
        match self.outcome {
            KillOutcome::AlreadyExited { run_id, reason } => json::Kill {
                action: Action::AlreadyExited,
                state: if run_id.is_some() {
                    State::Exited
                } else {
                    State::NoManagedRun
                },
                domain,
                server,
                run_id: run_id.map(str::to_owned),
                exit: reason.map(ToJson::to_json),
            },
            KillOutcome::Dispatched { run_id } => json::Kill {
                action: Action::KillSent,
                state: State::Killing,
                domain,
                server,
                run_id: Some(run_id.to_owned()),
                exit: None,
            },
            KillOutcome::Killed { run_id, reason } => json::Kill {
                action: Action::Killed,
                state: State::Exited,
                domain,
                server,
                run_id: Some(run_id.to_owned()),
                exit: Some(reason.to_json()),
            },
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Interactive => write_interactive(out, self),
            ConsoleMode::Plain => write_plain(out, self),
        }
    }
}

fn write_interactive(out: &mut impl Write, output: &Output<'_>) -> io::Result<()> {
    let style = OutputStyle::new();
    let mut stdout = ConsoleWriter::new(out);
    match output.outcome {
        KillOutcome::AlreadyExited { reason, .. } => {
            let subject = domain_subject(output.domain);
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
        KillOutcome::Dispatched { run_id } => writeln!(
            stdout,
            "{} {}",
            style.normal("Kill sent"),
            style.muted(format_args!("(run {})", text(run_id)))
        ),
        KillOutcome::Killed { run_id, reason } => writeln!(
            stdout,
            "{} {} {} {}",
            style_for_exit(&style, "Killed", reason),
            style.muted("·"),
            style.normal(exit_label(reason)),
            style.muted(format_args!("(run {})", text(run_id)))
        ),
    }
}

fn write_plain(out: &mut impl Write, output: &Output<'_>) -> io::Result<()> {
    let mut stdout = ConsoleWriter::new(out);
    let domain = output.domain.stable_label();
    match output.outcome {
        KillOutcome::AlreadyExited { run_id, reason } => {
            let state = if run_id.is_some() {
                "exited"
            } else {
                "no_managed_run"
            };
            write!(stdout, "Already exited (domain={domain}, state={state}")?;
            if let Some(reason) = reason {
                write!(stdout, ", exit={}", format_exit(reason))?;
            }
            if let Some(run_id) = run_id {
                write!(stdout, ", run_id={}", text(run_id))?;
            }
            writeln!(stdout, ")")
        }
        KillOutcome::Dispatched { run_id } => writeln!(
            stdout,
            "Kill sent (domain={domain}, state=killing, run_id={})",
            text(run_id)
        ),
        KillOutcome::Killed { run_id, reason } => writeln!(
            stdout,
            "Killed {domain} (exit={}, run_id={})",
            format_exit(reason),
            text(run_id)
        ),
    }
}
