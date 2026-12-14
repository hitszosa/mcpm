//! Output contract and Console-mode stderr diagnostics for `mcpm init` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco::operations::server::init::{InitRconOutcome, Initialized, Publication};
use kacco_lib::local::mc::server::{config::ImportedValue, identify::SkippedStatement};
use kacco_rich::rich;

use super::shared::snapshot;
use crate::{
    display::{
        console::ConsoleWriter,
        rich::{block, line, tip},
        style::{OutputStyle, text},
    },
    output::{self, ConsoleMode, ModeSpec, ToConsole, json::ToJson},
    server::RemoteInfo,
};

/// Supported output modes for `mcpm init` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mcpm init` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) initialized: &'a Initialized,
    pub(crate) full_command: bool,
    pub(crate) skipped_statements: &'a [SkippedStatement],
    pub(crate) remote: Option<&'a RemoteInfo>,
}

/// Stable JSON wire specifications for `mcpm init`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, server::shared::snapshot, shared::workspace};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm init --json`.
        pub(crate) struct Init {
            server: snapshot::json::ServerSnapshot,
            git: Option<workspace::json::Git>,
            publication: Option<{
                created: [String],
                replaced: [String],
                preserved: [String],
                removed: [String],
                imported: [ImportedSetting {
                    field: String,
                    value: #[serde(untagged)] enum {
                        String(String),
                        Boolean(bool),
                        Integer(i64),
                        Arguments([String]),
                    },
                }],
                entry_configured: bool,
            }>,
            rcon_outcome: Option<{
                status: #[serde(rename_all = "snake_case")] enum {
                    Enabled,
                    Disabled,
                    Warning,
                },
                port: Option<u16>,
                generated_password: Option<String>,
                message: Option<String>,
            }>,
            skipped_statements: [SkippedStatement {
                script: String,
                line: usize,
                reason: String,
            }],
            remote: Option<workspace::json::Remote>,
        }
    }

    impl JsonOutput for Init {}
}

impl ToJson for Output<'_> {
    type Spec = json::Init;

    fn to_json(&self) -> Self::Spec {
        use json::init::{
            Publication, RconOutcome, SkippedStatement as SkippedStatementJson,
            publication::{ImportedSetting, imported_setting::Value},
            rcon_outcome::Status,
        };

        let publication = self.initialized.publication.as_ref().map(|pub_| Publication {
            created: pub_
                .created
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            replaced: pub_
                .replaced
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            preserved: pub_
                .preserved
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            removed: pub_
                .removed
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            imported: pub_
                .imported
                .iter()
                .map(|item| ImportedSetting {
                    field: item.field.clone(),
                    value: match &item.value {
                        ImportedValue::String(v) => Value::String(v.clone()),
                        ImportedValue::Boolean(v) => Value::Boolean(*v),
                        ImportedValue::Integer(v) => Value::Integer(*v),
                        ImportedValue::Arguments(v) => Value::Arguments(v.clone()),
                    },
                })
                .collect(),
            entry_configured: pub_.entry_configured,
        });

        let rcon_outcome = self.initialized.rcon_outcome.as_ref().map(|outcome| match outcome {
            InitRconOutcome::Enabled {
                port,
                generated_password,
            } => RconOutcome {
                status: Status::Enabled,
                port: Some(*port),
                generated_password: generated_password.clone(),
                message: None,
            },
            InitRconOutcome::Disabled => RconOutcome {
                status: Status::Disabled,
                port: None,
                generated_password: None,
                message: None,
            },
            InitRconOutcome::Warning { message } => RconOutcome {
                status: Status::Warning,
                port: None,
                generated_password: None,
                message: Some(message.clone()),
            },
        });

        json::Init {
            server: self.initialized.server.to_json(),
            git: self.initialized.git.as_ref().map(ToJson::to_json),
            publication,
            rcon_outcome,
            skipped_statements: self
                .skipped_statements
                .iter()
                .map(|item| SkippedStatementJson {
                    script: item.script.to_string_lossy().into_owned(),
                    line: item.line,
                    reason: item.reason.clone(),
                })
                .collect(),
            remote: self.remote.map(ToJson::to_json),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        if let Some(git) = &self.initialized.git {
            git.to_console(out, mode)?;
        }
        snapshot::write_console(
            out,
            &self.initialized.server,
            self.full_command,
            self.remote,
            mode,
        )?;
        let launch_missing = self
            .initialized
            .server
            .configuration
            .as_ref()
            .is_some_and(|configuration| !configuration.launch);
        let mut output = ConsoleWriter::new(out);
        if mode == ConsoleMode::Plain {
            writeln!(output, "Status: initialized")?;
            if launch_missing {
                writeln!(output, "Launch config: missing")?;
            }
            return Ok(());
        }
        writeln!(output)?;
        let style = OutputStyle::new();
        block(
            &mut output,
            &rich!("[Initialized successfully.](success)"),
            &style,
        )?;
        if launch_missing {
            let server = &crate::program::roots().server;
            tip(
                &mut output,
                &rich!(
                    "
                     `launch.toml` is missing. Before running `{server} launch`:

                     - Import a startup script: run `{server} init --force --start-script run.sh`
                       (use `run.bat` on Windows).
                     - Configure it manually: rerun `{server} init --force` with the server identity,
                       `--entry`, and the original JVM and application arguments.

                     `--force` preserves `conf.toml` by default."
                ),
                &style,
            )?;
        }
        Ok(())
    }
}

/// Renders a skipped startup-script statement warning on stderr in Console mode.
pub(crate) fn write_skipped_statement(
    output: &mut impl Write,
    warning: &SkippedStatement,
) -> io::Result<()> {
    let style = OutputStyle::stderr();
    let path = text(&warning.script.display().to_string());
    let reason = text(&warning.reason);
    let line_num = warning.line;
    block(
        &mut ConsoleWriter::new(output),
        &rich!("[warning:](warning) Skipping `{path}:{line_num}`: {reason}"),
        &style,
    )
}

/// Renders filesystem publication diagnostics on stderr in Console mode, leaving stdout snapshots clean.
pub(crate) fn write_publication(
    output: &mut impl Write,
    publication: &Publication,
) -> io::Result<()> {
    let style = OutputStyle::stderr();
    let mut output = ConsoleWriter::new(output);
    for (action, paths) in [
        ("Created", &publication.created),
        ("Replaced", &publication.replaced),
        ("Preserved", &publication.preserved),
        ("Removed", &publication.removed),
    ] {
        for path in paths {
            writeln!(
                output,
                "{} {}",
                style.muted(action),
                style.muted(text(&path.display().to_string()))
            )?;
        }
    }
    if !publication.imported.is_empty() && !publication.preserved.is_empty() {
        let warning = rich!(
            "[Existing](warning) `conf.toml` [was preserved; source tuning settings were not
             merged.](warning)"
        );
        block(&mut output, &warning, &style)?;
    }
    Ok(())
}

/// Renders a non-fatal RCON configuration warning on stderr in Console mode.
pub(crate) fn write_rcon_warning(output: &mut impl Write, message: &str) -> io::Result<()> {
    let style = OutputStyle::stderr();
    let escaped = text(message);
    block(
        &mut ConsoleWriter::new(output),
        &rich!("[warning:](warning) {escaped}"),
        &style,
    )
}

/// Renders the final RCON setup outcome on stderr in Console mode.
pub(crate) fn write_rcon_outcome(
    output: &mut impl Write,
    outcome: &InitRconOutcome,
) -> io::Result<()> {
    let mut writer = ConsoleWriter::new(output);
    let style = OutputStyle::stderr();
    match outcome {
        InitRconOutcome::Enabled {
            port,
            generated_password,
        } => {
            block(
                &mut writer,
                &rich!("[Successfully configured RCON.](success)"),
                &style,
            )?;
            writeln!(
                writer,
                "{}",
                line(&rich!("RCON port: [{port}](secondary)"), &style)
            )?;
            if let Some(password) = generated_password {
                let message = if output::stderr_console_mode() == ConsoleMode::Interactive {
                    let escaped = text(password);
                    rich!("RCON password: [{escaped}](secondary)")
                } else {
                    rich!("Generated RCON password was written to `server.properties`.")
                };
                writeln!(writer, "{}", line(&message, &style))?;
            }
        }
        InitRconOutcome::Disabled => {
            block(
                &mut writer,
                &rich!(
                    "[Disabled incomplete RCON configuration in](muted) `server.properties`[.](muted)"
                ),
                &style,
            )?;
        }
        InitRconOutcome::Warning { message } => {
            write_rcon_warning(output, message)?;
        }
    }
    Ok(())
}
