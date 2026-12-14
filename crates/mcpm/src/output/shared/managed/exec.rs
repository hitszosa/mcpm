//! Unified output contract for `mcpm [node] exec` (`Console` Interactive/Plain, single-command
//! JSON Object, and `-i`/`--stdin` per-command NDJSON stream).

use std::io::{self, Write};

use kacco::{
    operations::shim::{CommandOutcome, CommandResult, CommandStatus},
    workspace::HostDomain,
};

use crate::{
    display::{style::OutputStyle, text},
    output::{ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson},
};

/// Supported output modes for `mcpm [node] exec` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified output model for one executed managed console command.
pub(crate) struct Output<'a> {
    pub(crate) run_id: &'a str,
    pub(crate) domain: HostDomain,
    pub(crate) command_id: &'a str,
    pub(crate) command: &'a str,
    pub(crate) result: &'a CommandResult,
}

/// Stable JSON wire specification for single-command `exec --json` and `exec -i --json` NDJSON.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Stable JSON payload for one executed managed console command.
        pub(crate) struct ExecResult {
            run_id: String,
            domain: String,
            command_id: String,
            command: String,
            status: String,
            channel: String,
            outcome: String,
            output: Option<String>,
            diagnostic: Option<String>,
        }
    }

    impl JsonOutput for ExecResult {}
}

impl StableLabel for CommandStatus {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Exited => "exited",
        }
    }
}

impl StableLabel for CommandOutcome {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Sent => "sent",
            Self::Unknown => "unknown",
        }
    }
}

impl ToJson for Output<'_> {
    type Spec = json::ExecResult;

    fn to_json(&self) -> Self::Spec {
        json::ExecResult {
            run_id: self.run_id.to_owned(),
            domain: self.domain.stable_label().to_owned(),
            command_id: self.command_id.to_owned(),
            command: self.command.to_owned(),
            status: self.result.status.stable_label().to_owned(),
            channel: self.result.channel.stable_label().to_owned(),
            outcome: self.result.result.stable_label().to_owned(),
            output: self.result.output.clone(),
            diagnostic: self.result.diagnostic.clone(),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match self.result.result {
            CommandOutcome::Completed => {
                let raw = self.result.output.as_deref().unwrap_or_default();
                let cleaned = text::clean(raw);
                if cleaned.is_empty() {
                    let mut stderr = io::stderr().lock();
                    match mode {
                        ConsoleMode::Interactive => {
                            let style = OutputStyle::stderr();
                            writeln!(stderr, "{}", style.muted("Command completed (no output)"))?;
                        }
                        ConsoleMode::Plain => {
                            writeln!(stderr, "Command completed (no output)")?;
                        }
                    }
                    stderr.flush()?;
                } else {
                    out.write_all(cleaned.as_bytes())?;
                    if !cleaned.ends_with('\n') {
                        writeln!(out)?;
                    }
                    out.flush()?;
                }
                if let Some(diagnostic) = &self.result.diagnostic {
                    write_diagnostic(diagnostic, mode)?;
                }
                Ok(())
            }
            CommandOutcome::Sent => {
                let mut stderr = io::stderr().lock();
                if let Some(diagnostic) = &self.result.diagnostic {
                    write_diagnostic_to(&mut stderr, diagnostic, mode)?;
                }
                match mode {
                    ConsoleMode::Interactive => {
                        let style = OutputStyle::stderr();
                        let channel = self.result.channel.stable_label();
                        let logs_cmd = match self.domain {
                            HostDomain::Server => crate::program::roots().server.command("logs"),
                            HostDomain::Node => crate::program::roots().node.command("logs"),
                        };
                        writeln!(
                            stderr,
                            "{}",
                            style.muted(format_args!(
                                "Sent via {channel} (no synchronous output; inspect logs with `{logs_cmd}`)"
                            ))
                        )?;
                    }
                    ConsoleMode::Plain => {
                        writeln!(stderr, "sent via stdin (no synchronous output)")?;
                    }
                }
                stderr.flush()
            }
            CommandOutcome::Unknown => {
                unreachable!("unknown command outcome must be rejected before rendering")
            }
        }
    }
}

fn write_diagnostic(diagnostic: &str, mode: ConsoleMode) -> io::Result<()> {
    let mut stderr = io::stderr().lock();
    write_diagnostic_to(&mut stderr, diagnostic, mode)?;
    stderr.flush()
}

fn write_diagnostic_to(
    stderr: &mut impl Write,
    diagnostic: &str,
    mode: ConsoleMode,
) -> io::Result<()> {
    match mode {
        ConsoleMode::Interactive => {
            let style = OutputStyle::stderr();
            writeln!(
                stderr,
                "{} {}",
                style.warning("Notice:"),
                style.muted(diagnostic)
            )
        }
        ConsoleMode::Plain => writeln!(stderr, "{diagnostic}"),
    }
}
