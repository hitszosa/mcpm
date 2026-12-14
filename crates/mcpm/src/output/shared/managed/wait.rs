//! Unified output contract for `mcpm [node] wait` (`Console` and `JSON`).

use std::{
    io::{self, Write},
    path::Path,
};

use kacco::{operations::shim::State, workspace::HostDomain};

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{
        ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson,
        shared::workspace::{exit_label, format_exit},
    },
};

/// Supported output modes for `mcpm [node] wait` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mcpm [node] wait` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) target: &'static str,
    pub(crate) domain: HostDomain,
    pub(crate) server: &'a Path,
    pub(crate) run_id: Option<&'a str>,
    pub(crate) state: Option<&'a State>,
}

/// Stable JSON wire specifications for `mcpm [node] wait --json`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, shared::managed::runtime};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm [node] wait --json`.
        pub(crate) struct Wait {
            target: String,
            domain: String,
            server: String,
            run_id: Option<String>,
            state: String,
            stage: Option<String>,
            rcon_status: Option<String>,
            exit: Option<runtime::json::ExitReason>,
        }
    }

    impl JsonOutput for Wait {}
}

impl ToJson for Output<'_> {
    type Spec = json::Wait;

    fn to_json(&self) -> Self::Spec {
        json::Wait {
            target: self.target.to_owned(),
            domain: self.domain.stable_label().to_owned(),
            server: self.server.to_string_lossy().into_owned(),
            run_id: self.run_id.map(str::to_owned),
            state: self
                .state
                .map_or("no_managed_run", StableLabel::stable_label)
                .to_owned(),
            stage: self
                .state
                .and_then(State::runtime)
                .map(|rt| rt.stable_label().to_owned()),
            rcon_status: self
                .state
                .and_then(State::rcon_status)
                .map(|status| status.stable_label().to_owned()),
            exit: self.state.and_then(State::exit_reason).map(ToJson::to_json),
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
    write!(
        stdout,
        "{} {}",
        style.success("Reached"),
        style.important(output.target)
    )?;
    if let Some(reason) = output.state.and_then(State::exit_reason) {
        write!(
            stdout,
            " {} {}",
            style.muted("·"),
            style.normal(exit_label(reason))
        )?;
    }
    if let Some(run_id) = output.run_id {
        write!(
            stdout,
            " {}",
            style.muted(format_args!("(run {})", text(run_id)))
        )?;
    } else {
        write!(stdout, " {}", style.muted("(no managed run)"))?;
    }
    writeln!(stdout)
}

fn write_plain(out: &mut impl Write, output: &Output<'_>) -> io::Result<()> {
    let mut stdout = ConsoleWriter::new(out);
    let state_label = output
        .state
        .map_or("no_managed_run", StableLabel::stable_label);
    write!(
        stdout,
        "Reached {} (domain={}, state={state_label}",
        output.target,
        output.domain.stable_label()
    )?;
    if let Some(stage) = output
        .state
        .and_then(State::runtime)
        .map(|rt| rt.stable_label())
    {
        write!(stdout, ", stage={stage}")?;
    }
    if let Some(rcon) = output
        .state
        .and_then(State::rcon_status)
        .map(|status| status.stable_label())
    {
        write!(stdout, ", rcon={rcon}")?;
    }
    if let Some(reason) = output.state.and_then(State::exit_reason) {
        write!(stdout, ", exit={}", format_exit(reason))?;
    }
    if let Some(run_id) = output.run_id {
        write!(stdout, ", run_id={}", text(run_id))?;
    }
    writeln!(stdout, ")")
}
