//! Console and Raw presentation for `mcpm exec` command results.

use std::io::{self, Write};

use anyhow::{Result, bail};
use kacco::{
    operations::shim::{Channel, CommandOutcome, CommandResult, CommandStatus},
    workspace::HostDomain,
};

use super::text;
use crate::{display::style::OutputStyle, terminal};

/// Renders one `mcpm exec` outcome to stdout/stderr and returns an error when execution failed
/// or ended with an unknown outcome.
pub(crate) fn write_result(result: &CommandResult, domain: HostDomain) -> Result<()> {
    if result.status != CommandStatus::Accepted {
        let detail = result
            .diagnostic
            .as_deref()
            .unwrap_or("Java has exited");
        bail!("{detail}");
    }

    let raw = !terminal::stdout_is_tty();
    match result.result {
        CommandOutcome::Completed => {
            let output = result.output.as_deref().unwrap_or_default();
            if raw {
                if !output.is_empty() {
                    let mut stdout = io::stdout().lock();
                    stdout.write_all(output.as_bytes())?;
                    if !output.ends_with('\n') {
                        writeln!(stdout)?;
                    }
                    stdout.flush()?;
                }
            } else {
                let cleaned = text::clean(output);
                if cleaned.is_empty() {
                    let mut stderr = io::stderr().lock();
                    let style = OutputStyle::stderr();
                    writeln!(stderr, "{}", style.muted("Command completed (no output)"))?;
                    stderr.flush()?;
                } else {
                    let mut stdout = io::stdout().lock();
                    stdout.write_all(cleaned.as_bytes())?;
                    if !cleaned.ends_with('\n') {
                        writeln!(stdout)?;
                    }
                    stdout.flush()?;
                }
            }
            if let Some(diagnostic) = &result.diagnostic {
                let mut stderr = io::stderr().lock();
                if raw {
                    writeln!(stderr, "{diagnostic}")?;
                } else {
                    let style = OutputStyle::stderr();
                    writeln!(
                        stderr,
                        "{} {}",
                        style.warning("Notice:"),
                        style.muted(diagnostic)
                    )?;
                }
                stderr.flush()?;
            }
            Ok(())
        }
        CommandOutcome::Sent => {
            let mut stderr = io::stderr().lock();
            if raw {
                if let Some(diagnostic) = &result.diagnostic {
                    writeln!(stderr, "{diagnostic}")?;
                }
                writeln!(stderr, "sent via stdin (no synchronous output)")?;
            } else {
                let style = OutputStyle::stderr();
                if let Some(diagnostic) = &result.diagnostic {
                    writeln!(
                        stderr,
                        "{} {}",
                        style.warning("Notice:"),
                        style.muted(diagnostic)
                    )?;
                }
                let channel = match result.channel {
                    Channel::Rcon => "rcon",
                    Channel::Stdin => "stdin",
                };
                let logs_cmd = match domain {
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
            stderr.flush()?;
            Ok(())
        }
        CommandOutcome::Unknown => {
            let detail = result
                .diagnostic
                .as_deref()
                .unwrap_or("command outcome is unknown; command was not replayed");
            bail!("{detail}");
        }
    }
}
