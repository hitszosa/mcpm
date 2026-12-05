//! Drives the shim's pure lifecycle from process, pipe, timer, and IPC events.

use super::*;
use kacco_lib::local::mc::{
    log::{ConsoleLogScanner, ServerStatusEvent},
    server::{
        config::ArgumentPort,
        launch::{JavaProcess, LaunchPlan, rcon},
        restart::{
            CompiledRestartPolicy, ExitObservation, ObservedCrashReport, RestartHistory,
            current_local_timestamp,
        },
    },
};
use std::{
    io::Read,
    process::{ChildStderr, ChildStdin, ChildStdout},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering},
    },
    time::Instant,
};
use tokio::{
    sync::{Mutex as AsyncMutex, Notify, Semaphore, watch},
    task::JoinSet,
    time::Instant as TimerInstant,
};

mod commands;
mod configuration;
mod crash;
mod ipc;
mod state;
mod status;

use commands::{CommandLane, GenerationCommandIo, remove_obsolete_command_databases};
use configuration::{GenerationConfiguration, Startup};
use state::{Generation, StateMachine, Transition, Work};

/// Shared shim runtime coordinating Java supervision, serialized commands, and IPC streams.
///
/// # Implementations
/// - `runtime/mod.rs`: Supervision loop, process spawning, drain finalization, and state projection
/// - `runtime/commands.rs`: RCON probing, `@kill`, and serialized command execution
/// - `runtime/ipc.rs`: IPC request routing and live log/status/command subscriptions
/// - `runtime/status.rs`: Full status projection and on-demand network observation
struct Runtime {
    reference: ShimRef,
    communication: Communication,
    launch_request_id: String,
    shim_config: crate::config::ShimConfig,
    rcon_timeout: Duration,
    shared: Mutex<Shared>,
    listeners: AtomicUsize,
    commands: AsyncMutex<CommandLane>,
    output: watch::Receiver<()>,
    status: watch::Sender<()>,
    command_updates: watch::Sender<()>,
    control: Notify,
    pipe_closed: Notify,
}

struct Shared {
    machine: StateMachine,
    logs: logs::Buffer,
    io_error: Option<String>,
    events: events::Events,
    output: Option<watch::Sender<()>>,
}

pub(super) async fn start(bootstrap: Bootstrap) -> Result<()> {
    let Bootstrap {
        launch,
        record,
        app_name,
        shim_config,
        rcon_timeout_ms,
        restart_defaults,
    } = bootstrap;
    if let Some(app_name) = &app_name {
        let layout = kacco_lib::config::AppLayout::from_app_name(app_name)?;
        kacco_lib::config::layout::init(layout)?;
    }
    let communication = launch.communication;
    let rcon_timeout = rcon_timeout_ms
        .filter(|&ms| ms > 0)
        .map(Duration::from_millis)
        .unwrap_or(kacco_lib::local::mc::server::DEFAULT_RCON_TIMEOUT);
    let directory = run_directory(&launch.server)?;
    // This shim owns one server. Relative paths stay valid if its folder is renamed.
    std::env::set_current_dir(&directory).context("failed to enter shim run directory")?;
    let directory = PathBuf::from(".");
    let _lock = lock(&directory.join(RUNNING_LOCK))?;
    let mut listener = Endpoint::for_key(&record.key)?.listen().map_err(|error| {
        if error.is::<kacco_exec::endpoint::AlreadyRunning>() {
            error.context(format!(
                "EndpointCollision: shim endpoint {} is already occupied; Java was not started",
                record.key
            ))
        } else {
            error
        }
    })?;
    // Only the owning shim reads properties, including strict initial RCON validation.
    let plan = launch.plan;
    let configuration = GenerationConfiguration::read(
        plan.directory(),
        launch.argument_port,
        communication,
        Startup::Initial,
    )?;
    remove_obsolete_command_databases(&directory)?;
    let previous = read_receipt(&directory)?;
    logs::remove_obsolete(
        &directory,
        previous
            .as_ref()
            .map(|receipt| receipt.snapshot.reference.run_id.as_str()),
    )?;
    let _hint = RunHint::create(&record)?;
    let policy = CompiledRestartPolicy::compile_with_defaults(&launch.restart, &restart_defaults)
        .context("invalid restart_on policy")?;
    let history = history::History::create_with_limits(
        &directory,
        &record.reference.run_id,
        shim_config.limits.history_bytes(),
        shim_config.limits.history_max_responses,
    )?;
    let (generation, command_io, spawned, rcon_ready) = spawn(&plan, configuration, 0)?;
    let (log_updates, output) = watch::channel(());
    let (status, _) = watch::channel(());
    let (command_updates, _) = watch::channel(());
    let runtime = Arc::new(Runtime {
        reference: ShimRef {
            server: PathBuf::new(),
            run_id: record.reference.run_id.clone(),
        },
        communication,
        launch_request_id: record.launch_request_id.clone(),
        shim_config,
        rcon_timeout,
        shared: Mutex::new(Shared {
            machine: StateMachine::with_pipe_drain_timeout(
                generation,
                rcon_ready,
                shim_config.timeouts.pipe_drain,
            ),
            logs: logs::Buffer::with_capacity(shim_config.limits.log_capacity_per_source()),
            io_error: None,
            events: events::Events::with_limits(
                shim_config.limits.events_bytes(),
                shim_config.limits.events_max_items,
            ),
            output: Some(log_updates),
        }),
        listeners: AtomicUsize::new(0),
        commands: AsyncMutex::new(CommandLane::new(history, command_io)),
        output,
        status,
        command_updates,
        control: Notify::new(),
        pipe_closed: Notify::new(),
    });
    let (java, mut pipes) = spawned.drain(&runtime, 0);
    let mut java = Some(java);
    publish(&directory.join("instance.json"), &record)?;
    let reply: std::result::Result<Launched, ErrorReport> = Ok(runtime.launched());
    if let Err(error) = write_frame(&mut tokio::io::stdout(), &reply).await {
        eprintln!("shim readiness acknowledgement lost; Java remains managed: {error:#}");
    }

    let capacity = Arc::new(Semaphore::new(shim_config.runtime.max_concurrent_ipc.max(1)));
    let mut tick = tokio::time::interval(shim_config.runtime.process_poll_interval);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut requests = JoinSet::new();
    let mut probes = JoinSet::new();
    runtime.start_probe(&mut probes, 0, rcon_ready);
    let mut restart_history = RestartHistory::new();
    let mut retired_commands = None;

    loop {
        let work = runtime.shared.lock().unwrap().machine.work();
        let deadline = match work {
            Work::Alive { kill_pending: true } => {
                runtime.poll_java(&mut java, &mut probes, &policy, true)?;
                continue;
            }
            Work::Alive {
                kill_pending: false,
            } => None,
            Work::Draining { until } => {
                if pipes.closed() || Instant::now() >= until {
                    if let Some(ever_connected) = retired_commands.take() {
                        runtime.finish_drain(
                            plan.directory(),
                            &policy,
                            &mut restart_history,
                            ever_connected,
                            pipes.take_crash_reports(),
                        );
                        continue;
                    }
                    None
                } else {
                    Some(TimerInstant::from_std(until))
                }
            }
            Work::Restarting {
                cancelled: true, ..
            } => {
                runtime.transition(StateMachine::end_restart);
                break;
            }
            Work::Restarting {
                deadline,
                cancelled: false,
            } if deadline <= Instant::now() => {
                let Some((spawned, generation, rcon_ready)) =
                    runtime.respawn(&plan, launch.argument_port).await
                else {
                    break;
                };
                let (process, new_pipes) = spawned.drain(&runtime, generation);
                java = Some(process);
                pipes = new_pipes;
                runtime.start_probe(&mut probes, generation, rcon_ready);
                continue;
            }
            Work::Restarting { deadline, .. } => Some(TimerInstant::from_std(deadline)),
            Work::Exited => break,
        };
        let alive = matches!(work, Work::Alive { .. });
        let draining = matches!(work, Work::Draining { .. });
        tokio::select! {
            _ = tick.tick(), if alive => {
                runtime.poll_java(&mut java, &mut probes, &policy, false)?;
            }
            _ = runtime.pipe_closed.notified(), if alive || draining => {
                if alive {
                    runtime.poll_java(&mut java, &mut probes, &policy, false)?;
                }
            }
            // An already-dispatched command retains its result. Reaping rejects new dispatches
            // immediately; retire the bundle as soon as the serialized exchange releases it.
            mut lane = runtime.commands.lock(), if draining && retired_commands.is_none() => {
                retired_commands = Some(lane.retire());
            }
            _ = runtime.control.notified() => {},
            _ = async { tokio::time::sleep_until(deadline.unwrap()).await }, if deadline.is_some() => {},
            _ = probes.join_next(), if !probes.is_empty() => {},
            _ = requests.join_next(), if !requests.is_empty() => {},
            connection = listener.accept() => {
                ipc::accept_connection(connection?, &capacity, &runtime, &mut requests);
            }
        }
    }

    // Finish an in-flight exchange before closing the shared result channel.
    {
        let _lane = runtime.commands.lock().await;
        runtime.shared.lock().unwrap().events.closed = true;
        runtime.command_updates.send_replace(());
    }
    {
        let mut shared = runtime.shared.lock().unwrap();
        shared.logs.closed = true;
        shared.output = None;
        shared.logs.persist(&directory, &record.reference.run_id)?;
        let receipt = Receipt {
            version: RECEIPT_VERSION,
            snapshot: runtime.snapshot_from(&shared).into(),
        };
        publish(&directory.join("finished.json"), &receipt)?;
    }
    // Final tail lives in a bounded receipt, not an empty resident shim.
    drop(listener);
    let _ = tokio::time::timeout(shim_config.timeouts.drain_on_exit, async {
        while requests.join_next().await.is_some() {}
    })
    .await;
    requests.abort_all();
    while requests.join_next().await.is_some() {}
    runtime.commands.lock().await.remove_history()?;
    remove_obsolete_command_databases(&directory)?;
    Ok(())
}

impl Runtime {
    fn poll_java(
        &self,
        java: &mut Option<JavaProcess>,
        probes: &mut JoinSet<()>,
        policy: &CompiledRestartPolicy,
        kill_pending: bool,
    ) -> Result<()> {
        let process = java.as_mut().expect("live generation owns Java process");
        if let Some(exit) = process.try_wait()? {
            *java = None;
            self.transition(|machine| machine.reap(exit, Instant::now(), !policy.is_empty()));
            probes.abort_all();
        } else if kill_pending {
            process.kill()?;
            self.transition(StateMachine::kill_delivered);
        }
        Ok(())
    }

    fn start_probe(self: &Arc<Self>, probes: &mut JoinSet<()>, generation: u64, rcon_ready: bool) {
        if rcon_ready {
            let runtime = self.clone();
            probes.spawn(async move { runtime.probe_rcon(generation).await });
        }
    }

    fn finish_drain(
        &self,
        directory: &Path,
        policy: &CompiledRestartPolicy,
        history: &mut RestartHistory,
        rcon_ever_connected: bool,
        raw_crash_reports: Vec<String>,
    ) {
        let reaped = self.shared.lock().unwrap().machine.reaped();
        let detected_reports = crash::resolve_crash_reports(&raw_crash_reports, directory);
        let observed_reports = detected_reports
            .iter()
            .map(|report| ObservedCrashReport {
                path: report.path.clone(),
                analysis: report
                    .analysis
                    .clone()
                    .map_err(|error| format!("{:#}", error.into_error())),
            })
            .collect();
        let reason =
            ExitReason::from_launch_exit(reaped.exit, reaped.killed_by_kacco, detected_reports);
        let observation = ExitObservation {
            exit: reaped.exit,
            killed_by_kacco: reaped.killed_by_kacco,
            stop_requested: reaped.stop_requested,
            crash_reports: observed_reports,
            uptime: reaped
                .exited_at
                .saturating_duration_since(reaped.started_at),
            rcon_ever_connected,
            now: current_local_timestamp(),
            at: reaped.exited_at,
        };
        let outcome = policy.evaluate(&observation, history);
        for message in &outcome.diagnostics {
            tracing::warn!("{message}");
        }
        let log_fields = match &outcome.decision {
            kacco_lib::local::mc::server::restart::RestartDecision::Restart {
                rule,
                delay,
                attempt,
            } => Some((
                rule.clone(),
                *attempt,
                u64::try_from(delay.as_millis()).unwrap_or(u64::MAX),
            )),
            _ => None,
        };
        let scheduled = self
            .transition(|machine| machine.finish_drain(reason, outcome.decision, Instant::now()));
        if scheduled && let Some((rule, attempt, delay_ms)) = log_fields {
            tracing::info!(%rule, attempt, delay_ms, "scheduling server auto-restart");
        }
    }

    async fn respawn(
        &self,
        plan: &LaunchPlan,
        argument_port: ArgumentPort,
    ) -> Option<(PipedJava, u64, bool)> {
        let id = {
            let mut shared = self.shared.lock().unwrap();
            let Some(id) = shared.machine.next_generation_id() else {
                self.apply(&mut shared, StateMachine::end_restart);
                return None;
            };
            id
        };
        let configuration = GenerationConfiguration::read(
            plan.directory(),
            argument_port,
            self.communication,
            Startup::Restart,
        );
        match configuration.and_then(|config| spawn(plan, config, id)) {
            Ok((generation, command_io, mut spawned, rcon_ready)) => {
                let mut lane = self.commands.lock().await;
                if self.transition(|machine| machine.respawn(generation, rcon_ready)) {
                    lane.install(command_io);
                    Some((spawned, id, rcon_ready))
                } else {
                    let _ = spawned.java.kill();
                    None
                }
            }
            Err(error) => {
                tracing::error!("failed to respawn Java during auto-restart: {error:#}");
                let mut shared = self.shared.lock().unwrap();
                shared.logs.push(
                    Source::Stderr,
                    format!("kacco: failed to respawn Java during auto-restart: {error:#}\n")
                        .into_bytes(),
                );
                if let Some(sender) = &shared.output {
                    sender.send_replace(());
                }
                self.apply(&mut shared, StateMachine::end_restart);
                None
            }
        }
    }

    fn transition<T>(&self, reduce: impl FnOnce(&mut StateMachine) -> Transition<T>) -> T {
        self.apply(&mut self.shared.lock().unwrap(), reduce)
    }

    fn apply<T>(
        &self,
        shared: &mut Shared,
        reduce: impl FnOnce(&mut StateMachine) -> Transition<T>,
    ) -> T {
        let Transition { action, changed } = reduce(&mut shared.machine);
        if changed {
            self.status.send_replace(());
        }
        action
    }

    fn launched(&self) -> Launched {
        Launched {
            reference: self.reference.clone(),
            initial_cursor: 0,
            state: self
                .shared
                .lock()
                .unwrap()
                .machine
                .project(Instant::now())
                .0,
        }
    }

    fn snapshot_from(&self, shared: &Shared) -> Snapshot {
        let (state, actual_channel) = shared.machine.project(Instant::now());
        Snapshot {
            reference: self.reference.clone(),
            state,
            communication: self.communication,
            actual_channel,
            logs: shared.logs.range(),
        }
    }
}

fn spawn(
    plan: &LaunchPlan,
    configuration: GenerationConfiguration,
    id: u64,
) -> Result<(Generation, GenerationCommandIo, PipedJava, bool)> {
    let mut java = JavaProcess::spawn(plan.clone())
        .map_err(crate::operations::server::shim::attach_executable_tip)?;
    let started_at = Instant::now();
    let stdin: ChildStdin = java.take_stdin().context("missing Java stdin")?;
    let stdout = java.take_stdout().context("missing Java stdout")?;
    let stderr = java.take_stderr().context("missing Java stderr")?;
    let GenerationConfiguration {
        planned_game_port,
        rcon_config,
        rcon_settings,
        configuration_error,
    } = configuration;
    let rcon_ready = rcon_settings.is_some();
    let generation = Generation::new(
        id,
        java.process_tree(),
        started_at,
        planned_game_port,
        rcon_config,
    );
    let command_io = GenerationCommandIo::new(id, stdin, rcon_settings, configuration_error);
    Ok((
        generation,
        command_io,
        PipedJava {
            java,
            stdout,
            stderr,
        },
        rcon_ready,
    ))
}

struct PipedJava {
    java: JavaProcess,
    stdout: ChildStdout,
    stderr: ChildStderr,
}

impl PipedJava {
    fn drain(self, runtime: &Arc<Runtime>, generation: u64) -> (JavaProcess, Arc<PipeProgress>) {
        let progress = Arc::new(PipeProgress::default());
        drain(
            self.stdout,
            Source::Stdout,
            generation,
            runtime.clone(),
            progress.clone(),
        );
        drain(
            self.stderr,
            Source::Stderr,
            generation,
            runtime.clone(),
            progress.clone(),
        );
        (self.java, progress)
    }
}

#[derive(Default)]
struct PipeProgress {
    closed: AtomicU8,
    stopping_seen: AtomicBool,
    crash_reports: Mutex<Vec<String>>,
}

impl PipeProgress {
    fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire) == 2
    }

    fn record_crash_reports(&self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let mut recorded = self.crash_reports.lock().unwrap();
        for path in paths {
            if !recorded.contains(&path) {
                recorded.push(path);
            }
        }
    }

    fn take_crash_reports(&self) -> Vec<String> {
        std::mem::take(&mut *self.crash_reports.lock().unwrap())
    }
}

fn drain(
    mut source: impl Read + Send + 'static,
    kind: Source,
    generation: u64,
    runtime: Arc<Runtime>,
    progress: Arc<PipeProgress>,
) {
    std::thread::spawn(move || {
        let mut bytes = vec![0; MAX_LOG_BLOCK_BYTES];
        let mut scanner = ConsoleLogScanner::default();
        loop {
            match source.read(&mut bytes) {
                Ok(0) => {
                    if progress.stopping_seen.load(Ordering::Acquire) {
                        scanner.mark_stopping();
                    }
                    let trailing = scanner.finish();
                    if trailing.status == Some(ServerStatusEvent::Stopping) {
                        progress.stopping_seen.store(true, Ordering::Release);
                    }
                    progress.record_crash_reports(trailing.crash_reports);
                    if let Some(event) = trailing.status {
                        runtime.transition(|machine| machine.observe_log(generation, event));
                    }
                    break;
                }
                Ok(length) => {
                    if progress.stopping_seen.load(Ordering::Acquire) {
                        scanner.mark_stopping();
                    }
                    let events = scanner.feed(&bytes[..length]);
                    if events.status == Some(ServerStatusEvent::Stopping) {
                        progress.stopping_seen.store(true, Ordering::Release);
                    }
                    progress.record_crash_reports(events.crash_reports);
                    let mut shared = runtime.shared.lock().unwrap();
                    if !shared.machine.accepts_logs(generation) {
                        break;
                    }
                    shared.logs.push(kind, bytes[..length].to_vec());
                    if let Some(sender) = &shared.output {
                        sender.send_replace(());
                    }
                    if let Some(event) = events.status {
                        runtime.apply(&mut shared, |machine| {
                            machine.observe_log(generation, event)
                        });
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    let mut shared = runtime.shared.lock().unwrap();
                    if shared.machine.accepts_logs(generation) {
                        shared.io_error = Some(format!("failed to read Java {kind:?}: {error}"));
                        if let Some(sender) = &shared.output {
                            sender.send_replace(());
                        }
                    }
                    break;
                }
            }
        }
        progress.closed.fetch_add(1, Ordering::AcqRel);
        runtime.pipe_closed.notify_one();
    });
}
