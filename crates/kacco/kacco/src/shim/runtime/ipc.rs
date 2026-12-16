//! Private IPC request dispatch and live log, status, and command subscriptions.

use super::*;

pub(super) fn accept_connection<R, W>(
    (mut reader, mut writer): (R, W),
    capacity: &Arc<Semaphore>,
    runtime: &Arc<Runtime>,
    requests: &mut tokio::task::JoinSet<()>,
) where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let Ok(permit) = capacity.clone().try_acquire_owned() else {
        return;
    };
    let runtime = runtime.clone();
    let ipc_io_timeout = runtime.shim_config.timeouts.ipc_io;
    requests.spawn(async move {
        let _permit = permit;
        let request =
            tokio::time::timeout(ipc_io_timeout, read_frame::<_, Request>(&mut reader)).await;
        let response = match request {
            Ok(Ok(Request::Logs(input))) => {
                if let Err(error) = runtime.subscribe(input, &mut reader, &mut writer).await {
                    let reply: std::result::Result<LogBatch, ErrorReport> =
                        Err(ErrorReport::capture(&error));
                    let _ = write_frame(&mut writer, &reply).await;
                }
                return;
            }
            Ok(Ok(Request::Commands(input))) => {
                if let Err(error) = runtime
                    .subscribe_commands(input, &mut reader, &mut writer)
                    .await
                {
                    let reply: std::result::Result<CommandEvent, ErrorReport> =
                        Err(ErrorReport::capture(&error));
                    let _ = write_frame(&mut writer, &reply).await;
                }
                return;
            }
            Ok(Ok(Request::Status(input))) => {
                if let Err(error) = runtime
                    .subscribe_status(input, &mut reader, &mut writer)
                    .await
                {
                    let reply: std::result::Result<Snapshot, ErrorReport> =
                        Err(ErrorReport::capture(&error));
                    let _ = write_frame(&mut writer, &reply).await;
                }
                return;
            }
            Ok(Ok(request)) => runtime.handle(request).await,
            Ok(Err(error)) => Err(error),
            Err(error) => Err(error.into()),
        }
        .map_err(|error| ErrorReport::capture(&error));
        let _ = tokio::time::timeout(ipc_io_timeout, write_frame(&mut writer, &response)).await;
    });
}

impl Runtime {
    fn check_expected_domain(&self, expected: Option<HostDomain>) -> Result<()> {
        if let Some(expected) = expected
            && expected != self.mode.domain()
        {
            bail!(
                "managed instance belongs to a {} workspace; this operation requires a {} workspace",
                self.mode.domain(),
                expected
            );
        }
        Ok(())
    }

    async fn subscribe<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
        &self,
        mut input: LogsInput,
        reader: &mut R,
        writer: &mut W,
    ) -> Result<()> {
        ensure!(
            input.reference.run_id == self.reference.run_id,
            "EndpointCollision: refusing logs for a different run"
        );
        self.check_expected_domain(input.expected_domain)?;
        let mut channel = self.output.clone();
        channel.borrow_and_update();
        loop {
            let (batch, latest) = {
                let data = self.shared.lock().unwrap();
                if let Some(error) = &data.io_error {
                    bail!("{error}");
                }
                (data.logs.read(&input)?, data.logs.range().latest)
            };
            let finished = batch.finished;
            input.cursor = Some(batch.next_cursor);
            if !batch.batch.is_empty() || batch.gap.is_some() || finished {
                let reply: std::result::Result<LogBatch, ErrorReport> = Ok(batch);
                tokio::select! {
                    _ = reader.read_u8() => return Ok(()),
                    sent = write_frame(writer, &reply) => sent?,
                }
            }
            if finished {
                return Ok(());
            }
            if input.cursor.is_some_and(|cursor| cursor < latest) {
                continue;
            }
            tokio::select! {
                _ = reader.read_u8() => return Ok(()),
                _ = channel.changed() => {},
            }
        }
    }

    async fn subscribe_status<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
        &self,
        input: StatusInput,
        reader: &mut R,
        writer: &mut W,
    ) -> Result<()> {
        ensure!(
            input.reference.run_id == self.reference.run_id,
            "EndpointCollision: refusing status for a different run"
        );
        self.check_expected_domain(input.expected_domain)?;
        // Register before taking the initial snapshot, so no transition can fall between them.
        let mut changed = self.status.subscribe();
        changed.borrow_and_update();
        let default_interval_ms = self.shim_config.runtime.default_status_interval_ms();
        let interval = input.interval_with_default(default_interval_ms);
        let timeout = input.timeout_with_default(default_interval_ms);
        let mut heartbeat =
            tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let snapshot = self.snapshot_from(&self.shared.lock().unwrap());
            let exited = snapshot.state.is_exited();
            if exited && matches!(self.mode, RuntimeMode::Node) {
                let mut done = self.teardown_done.subscribe();
                while !*done.borrow_and_update() {
                    tokio::select! {
                        _ = reader.read_u8() => return Ok(()),
                        changed = done.changed() => {
                            if changed.is_err() {
                                break;
                            }
                        }
                        _ = heartbeat.tick() => {
                            let mut keepalive = snapshot.clone();
                            keepalive.state = State::Stopping {
                                runtime: RuntimeState::Node {
                                    stage: NodeStage::Stopping,
                                },
                            };
                            let reply: std::result::Result<Snapshot, ErrorReport> = Ok(keepalive);
                            tokio::select! {
                                _ = reader.read_u8() => return Ok(()),
                                sent = tokio::time::timeout(timeout, write_frame(writer, &reply)) => {
                                    sent.context("state Channel write timed out")??;
                                }
                            }
                        }
                    }
                }
            }
            let reply: std::result::Result<Snapshot, ErrorReport> = Ok(snapshot);
            tokio::select! {
                _ = reader.read_u8() => return Ok(()),
                sent = tokio::time::timeout(timeout, write_frame(writer, &reply)) => {
                    sent.context("state Channel write timed out")??;
                }
            }
            if exited {
                return Ok(());
            }
            tokio::select! {
                _ = reader.read_u8() => return Ok(()),
                update = changed.changed() => { update.context("state notification Channel closed before Java exit")?; },
                _ = heartbeat.tick() => {},
            }
        }
    }

    async fn subscribe_commands<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
        &self,
        input: CommandsInput,
        reader: &mut R,
        writer: &mut W,
    ) -> Result<()> {
        ensure!(
            input.reference.run_id == self.reference.run_id,
            "command results belong to a different run"
        );
        self.check_expected_domain(input.expected_domain)?;
        let mut updates = self.command_updates.subscribe();
        let mut cursor = self.shared.lock().unwrap().events.next;
        let ready: std::result::Result<CommandEvent, ErrorReport> = Ok(CommandEvent::Ready);
        write_frame(writer, &ready).await?;
        let _listener = CommandListener::new(&self.listeners);
        loop {
            updates.borrow_and_update();
            let event = self.shared.lock().unwrap().events.read(&mut cursor);
            if let Some(event) = event {
                let done = matches!(&*event, CommandEvent::Done);
                let reply: std::result::Result<&CommandEvent, ErrorReport> = Ok(&event);
                tokio::select! {
                    _ = reader.read_u8() => return Ok(()),
                    sent = write_frame(writer, &reply) => sent?,
                }
                if done {
                    return Ok(());
                }
            } else {
                tokio::select! {
                    _ = reader.read_u8() => return Ok(()),
                    changed = updates.changed() => { changed?; },
                }
            }
        }
    }

    pub(super) fn command_event(
        &self,
        listener_id: String,
        command_id: String,
        text: String,
        result: CommandResult,
    ) {
        self.shared
            .lock()
            .unwrap()
            .events
            .push(CommandEvent::Completed {
                listener_id,
                command_id,
                text,
                result,
            });
        self.command_updates.send_replace(());
    }

    async fn handle(&self, request: Request) -> Result<Value> {
        ensure!(
            request.run_id() == Some(self.reference.run_id.as_str()),
            "EndpointCollision: endpoint belongs to a different run; refusing request"
        );
        self.check_expected_domain(request.expected_domain())?;
        match request {
            Request::FullStatus { .. } => Ok(serde_json::to_value(self.full_status().await)?),
            Request::LaunchResult { request_id, .. } => {
                ensure!(
                    request_id == self.launch_request_id,
                    "AlreadyRunning: this workspace has an active Java process; use attach"
                );
                Ok(serde_json::to_value(self.launched())?)
            }
            Request::Inspect(_) => Ok(serde_json::to_value(
                self.snapshot_from(&self.shared.lock().unwrap()),
            )?),
            Request::Kill(input) => Ok(serde_json::to_value(self.kill(input)?)?),
            Request::Logs(_) => bail!("log subscription requires a dedicated channel"),
            Request::Status(_) => bail!("state subscription requires a dedicated channel"),
            Request::Commands(_) => bail!("command results require a dedicated channel"),
            Request::Command(input) => Ok(serde_json::to_value(self.command(input).await?)?),
        }
    }
}

struct CommandListener<'a>(&'a AtomicUsize);

impl<'a> CommandListener<'a> {
    fn new(listeners: &'a AtomicUsize) -> Self {
        listeners.fetch_add(1, Ordering::Relaxed);
        Self(listeners)
    }
}

impl Drop for CommandListener<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}
