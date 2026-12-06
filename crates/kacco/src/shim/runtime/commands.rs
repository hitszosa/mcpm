//! Serialized generation command I/O, command history, structured `GracefulStop` resolution,
//! and control requests.

use std::io::Write;

use super::state::{CommandAction, KillAction};
use super::*;

pub(super) struct CommandLane {
    history: Option<history::History>,
    active: Option<GenerationCommandIo>,
}

impl CommandLane {
    pub(super) fn new(history: history::History, active: GenerationCommandIo) -> Self {
        Self {
            history: Some(history),
            active: Some(active),
        }
    }

    pub(super) fn install(&mut self, active: GenerationCommandIo) {
        self.active = Some(active);
    }

    pub(super) fn retire(&mut self) -> bool {
        matches!(
            self.active.take().map(|active| active.transport),
            Some(CommandTransport::Server {
                ever_connected: true,
                ..
            })
        )
    }

    pub(super) fn remove_history(&mut self) -> Result<()> {
        if let Some(history) = self.history.take() {
            history.remove()?;
        }
        Ok(())
    }
}

pub(super) struct GenerationCommandIo {
    id: u64,
    transport: CommandTransport,
}

impl GenerationCommandIo {
    pub(super) fn server(
        id: u64,
        stdin: std::process::ChildStdin,
        rcon_settings: Option<rcon::Settings>,
        configuration_error: Option<String>,
    ) -> Self {
        Self {
            id,
            transport: CommandTransport::Server {
                stdin: Some(stdin),
                rcon_settings,
                configuration_error,
                connection: None,
                ever_connected: false,
            },
        }
    }

    pub(super) fn node(id: u64, stdin: std::process::ChildStdin) -> Self {
        Self {
            id,
            transport: CommandTransport::Node { stdin: Some(stdin) },
        }
    }
}

#[expect(
    clippy::large_enum_variant,
    reason = "Only one active generation command transport exists per shim"
)]
pub(super) enum CommandTransport {
    Server {
        stdin: Option<std::process::ChildStdin>,
        rcon_settings: Option<rcon::Settings>,
        configuration_error: Option<String>,
        connection: Option<rcon::Connection>,
        ever_connected: bool,
    },
    Node {
        stdin: Option<std::process::ChildStdin>,
    },
}

impl Runtime {
    /// One serialized authentication attempt at a time; never restart initial discovery.
    pub(super) async fn probe_rcon(&self, generation: u64) {
        let RuntimeMode::Server { rcon_timeout, .. } = self.mode else {
            return;
        };
        loop {
            {
                let mut lane = self.commands.lock().await;
                let Some(active) = lane
                    .active
                    .as_mut()
                    .filter(|active| active.id == generation)
                else {
                    return;
                };
                let CommandTransport::Server {
                    rcon_settings,
                    connection,
                    ever_connected,
                    ..
                } = &mut active.transport
                else {
                    return;
                };
                let Some(process) = self.shared.lock().unwrap().machine.probe(generation) else {
                    return;
                };
                if let Some(existing) = connection.as_ref() {
                    if !existing.is_connected() {
                        *connection = None;
                        self.transition(|machine| machine.rcon(generation, false));
                    }
                } else if !*ever_connected
                    && let Some(settings) = rcon_settings.as_ref()
                    && let Ok(connected) = rcon::Connection::connect_owned_with_timeout(
                        settings,
                        &process,
                        rcon_timeout,
                    )
                    .await
                {
                    let mut shared = self.shared.lock().unwrap();
                    if shared.machine.probe(generation).is_some() {
                        *connection = Some(connected);
                        *ever_connected = true;
                        self.apply(&mut shared, |machine| machine.rcon(generation, true));
                    }
                }
            }
            tokio::time::sleep(self.shim_config.runtime.rcon_probe_interval).await;
        }
    }

    pub(super) fn kill(&self, input: ControlInput) -> Result<KillResult> {
        ensure!(
            uuid::Uuid::parse_str(&input.listener_id).is_ok(),
            "invalid Listener identity"
        );
        ensure!(
            !input.command_id.is_empty() && input.command_id.len() <= 128,
            "invalid command id"
        );
        let mut shared = self.shared.lock().unwrap();
        let action = self.apply(&mut shared, |machine| machine.kill());
        let (channel, cancelled) = match action {
            KillAction::AlreadyExited => return Ok(KillResult::AlreadyExited),
            KillAction::Pending => return Ok(KillResult::Accepted),
            KillAction::Terminate(channel) => (channel, false),
            KillAction::Cancelled(channel) => (channel, true),
        };
        shared.events.push(CommandEvent::Completed {
            listener_id: input.listener_id,
            command_id: input.command_id,
            text: "@kill".into(),
            result: CommandResult {
                status: CommandStatus::Accepted,
                channel,
                output: cancelled.then(|| "Cancelled pending auto-restart".into()),
                result: if cancelled {
                    CommandOutcome::Completed
                } else {
                    CommandOutcome::Sent
                },
                diagnostic: None,
            },
        });
        self.command_updates.send_replace(());
        drop(shared);
        self.control.notify_one();
        Ok(KillResult::Accepted)
    }

    pub(super) async fn command(&self, input: CommandInput) -> Result<CommandResult> {
        ensure!(
            !input.command_id.is_empty() && input.command_id.len() <= 128,
            "invalid command id"
        );
        ensure!(
            uuid::Uuid::parse_str(&input.listener_id).is_ok(),
            "invalid Listener identity"
        );
        if matches!(self.mode, RuntimeMode::Node) && input.require_rcon {
            bail!("RCON is not supported for Velocity Node workspaces");
        }

        let profile = self.mode.profile();
        let (text, is_stop, is_graceful_stop) = match input.payload {
            CommandPayload::GracefulStop => (profile.graceful_stop_command().to_owned(), true, true),
            CommandPayload::Literal(text) => {
                ensure!(
                    text.len() <= 16 * 1024 && !text.contains(['\0', '\n', '\r']),
                    "command must be one line of at most 16 KiB"
                );
                let is_stop = profile.is_stop_command(&text);
                (text, is_stop, false)
            }
        };

        let mut lane = self.commands.lock().await;
        let action = self.transition(|machine| machine.command(is_stop && !input.require_rcon));
        let (generation, process) = match action {
            CommandAction::Dispatch {
                generation,
                process,
            } => (generation, process),
            CommandAction::Cancelled(channel) => {
                let result = CommandResult {
                    status: CommandStatus::Accepted,
                    channel,
                    output: Some("Cancelled pending auto-restart".into()),
                    result: CommandOutcome::Completed,
                    diagnostic: None,
                };
                if input.visibility == CommandVisibility::User {
                    self.command_event(
                        input.listener_id,
                        input.command_id,
                        text,
                        result.clone(),
                    );
                }
                self.control.notify_one();
                return Ok(result);
            }
            CommandAction::Unavailable {
                channel,
                restarting,
            } => {
                if input.require_rcon {
                    bail!(
                        "{}",
                        if restarting {
                            "RCON is required while Java is restarting"
                        } else {
                            "RCON is required but Java has exited"
                        }
                    );
                }
                return Ok(CommandResult {
                    status: CommandStatus::Exited,
                    channel,
                    output: None,
                    result: CommandOutcome::Unknown,
                    diagnostic: Some(
                        if restarting {
                            "Java is restarting; send @stop or @kill to cancel"
                        } else {
                            "Java has exited"
                        }
                        .into(),
                    ),
                });
            }
        };
        let mut hash = blake3::Hasher::new();
        hash.update(&[
            u8::from(input.visibility == CommandVisibility::Internal),
            u8::from(input.require_rcon),
            u8::from(is_graceful_stop),
        ]);
        hash.update(text.as_bytes());
        let digest = hash.finalize().to_hex().to_string();
        let identity = format!("{}:{}", input.listener_id, input.command_id);
        let CommandLane { history, active } = &mut *lane;
        let active = active
            .as_mut()
            .filter(|active| active.id == generation)
            .expect("dispatch has active generation command I/O");
        let history = history.as_mut().expect("active command history");
        if let Some(previous) = history.find(&identity, &digest)? {
            return Ok(previous);
        }

        let (ticket, mut result) = match &mut active.transport {
            CommandTransport::Node { stdin } => {
                ensure!(
                    !input.require_rcon,
                    "RCON is not supported for Velocity Node workspaces"
                );
                let mut result = CommandResult {
                    status: CommandStatus::Accepted,
                    channel: Channel::Stdin,
                    output: None,
                    result: CommandOutcome::Unknown,
                    diagnostic: None,
                };
                let ticket = match history.prepare(identity, digest, &result)? {
                    history::Prepared::Existing(previous) => return Ok(previous),
                    history::Prepared::Pending(ticket) => ticket,
                };
                if is_stop {
                    self.transition(|machine| machine.begin_stop(generation));
                }
                match write_stdin_line(stdin, &text).await? {
                    Ok(()) => result.result = CommandOutcome::Sent,
                    Err(error) => {
                        result.diagnostic = Some(format!(
                            "stdin outcome unknown; command was not replayed: {error:#}"
                        ));
                    }
                }
                (ticket, result)
            }
            CommandTransport::Server {
                stdin,
                rcon_settings,
                configuration_error,
                connection,
                ever_connected,
            } => {
                let RuntimeMode::Server { rcon_timeout, .. } = self.mode else {
                    unreachable!("Server command transport requires Server runtime mode");
                };
                let attempt = match connection.take().filter(rcon::Connection::is_connected) {
                    Some(existing) => Some(Ok(existing)),
                    None => match rcon_settings.as_ref() {
                        Some(settings) => Some(
                            rcon::Connection::connect_owned_with_timeout(
                                settings,
                                &process,
                                rcon_timeout,
                            )
                            .await,
                        ),
                        None => None,
                    },
                };
                if input.require_rcon && !matches!(attempt, Some(Ok(_))) {
                    self.transition(|machine| machine.rcon(generation, false));
                    match attempt {
                        Some(Err(error)) => {
                            return Err(error.context("RCON is required but unavailable"));
                        }
                        None => {
                            if let Some(config_error) = configuration_error {
                                bail!(
                                    "RCON is required but configuration is invalid: {config_error}"
                                );
                            }
                            bail!("RCON is required but not enabled for this server");
                        }
                        Some(Ok(_)) => unreachable!(),
                    }
                }
                let mut result = CommandResult {
                    status: CommandStatus::Accepted,
                    channel: Channel::Stdin,
                    output: None,
                    result: CommandOutcome::Unknown,
                    diagnostic: configuration_error.clone(),
                };
                let ticket = match history.prepare(identity, digest, &result)? {
                    history::Prepared::Existing(previous) => return Ok(previous),
                    history::Prepared::Pending(ticket) => ticket,
                };
                if is_stop {
                    self.transition(|machine| machine.begin_stop(generation));
                }
                match attempt {
                    Some(Ok(mut connected)) => {
                        *ever_connected = true;
                        self.transition(|machine| machine.rcon(generation, true));
                        result.channel = Channel::Rcon;
                        self.transition(|machine| {
                            machine.command_channel(generation, Channel::Rcon)
                        });
                        match connected.execute(&text).await {
                            Ok(output) => {
                                result.output = Some(output);
                                result.result = CommandOutcome::Completed;
                                *connection = Some(connected);
                            }
                            Err(error) => {
                                self.transition(|machine| machine.rcon(generation, false));
                                result.diagnostic = Some(format!(
                                    "RCON outcome unknown; command was not replayed: {error:#}"
                                ));
                            }
                        }
                    }
                    connect => {
                        self.transition(|machine| machine.rcon(generation, false));
                        if let Some(Err(error)) = connect {
                            result.diagnostic = Some(format!(
                                "RCON unavailable: {}",
                                summarize_error(&ErrorReport::capture(&error))
                            ));
                        }
                        self.transition(|machine| {
                            machine.command_channel(generation, Channel::Stdin)
                        });
                        match write_stdin_line(stdin, &text).await? {
                            Ok(()) => result.result = CommandOutcome::Sent,
                            Err(error) => {
                                result.diagnostic = Some(format!(
                                    "stdin outcome unknown; command was not replayed: {error:#}"
                                ));
                            }
                        }
                    }
                }
                (ticket, result)
            }
        };

        if let Err(error) = history.complete(ticket, &result) {
            let diagnostic = result.diagnostic.get_or_insert_with(String::new);
            diagnostic.push_str(&format!("; failed to retain command outcome: {error:#}"));
        }
        if input.visibility == CommandVisibility::User {
            self.command_event(input.listener_id, input.command_id, text, result.clone());
        }
        Ok(result)
    }
}

async fn write_stdin_line(
    slot: &mut Option<std::process::ChildStdin>,
    text: &str,
) -> Result<Result<()>> {
    let stdin = slot.take();
    let line = text.to_owned();
    let (stdin, sent) = tokio::task::spawn_blocking(move || {
        let Some(mut stdin) = stdin else {
            return (None, Err(anyhow::anyhow!("Java stdin is closed")));
        };
        let sent = (|| -> Result<()> {
            stdin.write_all(line.as_bytes())?;
            stdin.write_all(b"\n")?;
            stdin.flush()?;
            Ok(())
        })();
        (Some(stdin), sent)
    })
    .await?;
    *slot = stdin;
    Ok(sent)
}

/// Only generated databases are removed, while the running lock excludes all other shims.
pub(super) fn remove_obsolete_command_databases(directory: &Path) -> Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(rest) = name.strip_prefix("commands-") else {
            continue;
        };
        let Some((id, suffix)) = rest.split_at_checked(36) else {
            continue;
        };
        if uuid::Uuid::parse_str(id).is_err() {
            continue;
        }
        if suffix.is_empty() && entry.file_type()?.is_dir() {
            std::fs::remove_dir_all(entry.path())
                .context("failed to remove completed command history")?;
        } else if [".sqlite", ".sqlite-journal", ".sqlite-wal", ".sqlite-shm"].contains(&suffix) {
            std::fs::remove_file(entry.path())
                .with_context(|| format!("failed to remove completed command database {name}"))?;
        }
    }
    Ok(())
}

fn summarize_error(report: &ErrorReport) -> String {
    let mut parts = Vec::new();
    if !report.message.is_empty() {
        parts.push(report.message.clone());
    }
    parts.extend(report.causes.iter().cloned());
    if !report.branches.is_empty() {
        let branches = report
            .branches
            .iter()
            .map(summarize_error)
            .filter(|branch| !branch.is_empty())
            .collect::<Vec<_>>()
            .join("; ");
        if !branches.is_empty() {
            parts.push(branches);
        }
    }
    parts.join(": ")
}
