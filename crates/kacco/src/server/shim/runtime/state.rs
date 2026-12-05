//! Pure Java lifecycle transitions, generation ownership, and compatibility projection for shim IPC.

use super::{Channel, ExitReason, PlannedGamePortInfo, RconStatus, ServerStatus, State};
use kacco_lib::local::mc::{
    log::ServerStatusEvent,
    server::{
        launch::{LaunchExit, ProcessTree},
        properties::RconEndpointConfig,
        restart::RestartDecision,
    },
};
use std::time::{Duration, Instant};

pub(super) struct StateMachine<P = ProcessTree> {
    phase: Phase<P>,
    pipe_drain_timeout: Duration,
}

impl<P: Clone> StateMachine<P> {
    pub(super) fn with_pipe_drain_timeout(
        generation: Generation<P>,
        rcon_ready: bool,
        pipe_drain_timeout: Duration,
    ) -> Self {
        Self {
            phase: Phase::Alive(AliveState::new(generation, rcon_ready)),
            pipe_drain_timeout,
        }
    }

    pub(super) fn generation(&self) -> Option<&Generation<P>> {
        match &self.phase {
            Phase::Alive(alive) => Some(&alive.generation),
            _ => None,
        }
    }

    pub(super) fn project(&self, now: Instant) -> (State, Channel) {
        match &self.phase {
            Phase::Alive(alive) => alive.presentation.project(),
            Phase::Draining(draining) => draining.project(),
            Phase::Restarting(restarting) => (
                State::Restarting {
                    previous_exit: restarting.previous_exit.clone(),
                    rule: restarting.rule.clone(),
                    attempt: restarting.attempt,
                    delay_ms: restarting.delay_ms,
                    remaining_ms: millis(restarting.deadline.saturating_duration_since(now)),
                },
                restarting.channel,
            ),
            Phase::Exited { reason, channel } => (
                State::Exited {
                    reason: reason.clone(),
                },
                *channel,
            ),
        }
    }

    pub(super) fn work(&self) -> Work {
        match &self.phase {
            Phase::Alive(alive) => Work::Alive {
                kill_pending: matches!(
                    alive.presentation.activity,
                    Activity::Killing {
                        delivered: false,
                        ..
                    }
                ),
            },
            Phase::Draining(draining) => Work::Draining {
                until: draining.reaped.exited_at + self.pipe_drain_timeout,
            },
            Phase::Restarting(restarting) => Work::Restarting {
                deadline: restarting.deadline,
                cancelled: restarting.cancellation == RestartCancellation::Cancelled,
            },
            Phase::Exited { .. } => Work::Exited,
        }
    }

    pub(super) fn accepts_logs(&self, generation: u64) -> bool {
        match &self.phase {
            Phase::Alive(alive) => alive.generation.id == generation,
            Phase::Draining(draining) => draining.reaped.generation_id == generation,
            _ => false,
        }
    }

    pub(super) fn observe_log(
        &mut self,
        generation: u64,
        event: ServerStatusEvent,
    ) -> Transition<()> {
        let Some(presentation) = self.live_presentation(generation) else {
            return Transition::silent(());
        };
        if matches!(presentation.activity, Activity::Killing { .. })
            || presentation.server_status == ServerStatus::Stopping
        {
            return Transition::silent(());
        }
        let current = presentation.server_status;
        let next = match (current, event) {
            (
                ServerStatus::Done,
                ServerStatusEvent::GeneratingChunks(_) | ServerStatusEvent::Done,
            ) => current,
            (_, ServerStatusEvent::GeneratingChunks(progress)) => {
                ServerStatus::GeneratingChunks(progress)
            }
            (_, ServerStatusEvent::Done) => ServerStatus::Done,
            (_, ServerStatusEvent::Stopping) => ServerStatus::Stopping,
        };
        presentation.server_status = next;
        Transition::new((), next != current)
    }

    /// Returns the live Java process handle while RCON probing is permitted for `generation`.
    pub(super) fn probe(&self, generation: u64) -> Option<P> {
        match &self.phase {
            Phase::Alive(alive)
                if alive.generation.id == generation
                    && matches!(alive.presentation.activity, Activity::Running) =>
            {
                Some(alive.generation.process.clone())
            }
            _ => None,
        }
    }

    pub(super) fn rcon(&mut self, generation: u64, connected: bool) -> Transition<()> {
        let Some(presentation) = self.live_presentation(generation) else {
            return Transition::silent(());
        };
        if presentation.rcon_status == RconStatus::Unavailable
            || matches!(presentation.activity, Activity::Killing { .. })
        {
            return Transition::silent(());
        }
        let current = presentation.rcon_status;
        let target = if connected && !presentation.activity.stop_requested() {
            RconStatus::Connected
        } else {
            RconStatus::Unknown
        };
        presentation.rcon_status = target;
        Transition::new((), current != target)
    }

    pub(super) fn command_channel(&mut self, generation: u64, channel: Channel) -> Transition<()> {
        let current = match &mut self.phase {
            Phase::Alive(alive) if alive.generation.id == generation => {
                &mut alive.presentation.channel
            }
            // Let the last in-flight command publish its effective channel for the same run.
            Phase::Draining(draining) if draining.reaped.generation_id == generation => {
                &mut draining.channel
            }
            _ => return Transition::silent(()),
        };
        let changed = *current != channel;
        *current = channel;
        Transition::new((), changed)
    }

    pub(super) fn command(&mut self, allow_cancel: bool) -> Transition<CommandAction<P>> {
        let (channel, cancellation) = match &mut self.phase {
            Phase::Alive(alive) => {
                let generation = &alive.generation;
                return Transition::silent(CommandAction::Dispatch {
                    generation: generation.id,
                    process: generation.process.clone(),
                });
            }
            Phase::Draining(DrainingState {
                channel,
                cancellation: Some(cancellation),
                ..
            }) => (*channel, cancellation),
            Phase::Restarting(restarting) => (restarting.channel, &mut restarting.cancellation),
            Phase::Draining(draining) => {
                return Transition::silent(CommandAction::Unavailable {
                    channel: draining.channel,
                    restarting: false,
                });
            }
            Phase::Exited { channel, .. } => {
                return Transition::silent(CommandAction::Unavailable {
                    channel: *channel,
                    restarting: false,
                });
            }
        };
        if allow_cancel && cancellation.cancel() {
            Transition::silent(CommandAction::Cancelled(channel))
        } else {
            Transition::silent(CommandAction::Unavailable {
                channel,
                restarting: true,
            })
        }
    }

    pub(super) fn begin_stop(&mut self, generation: u64) -> Transition<()> {
        let presentation = match &mut self.phase {
            Phase::Alive(alive) if alive.generation.id == generation => &mut alive.presentation,
            // A dispatch can prepare its history ticket while Java is being reaped.
            Phase::Draining(draining) if draining.reaped.generation_id == generation => {
                draining.reaped.stop_requested = true;
                return Transition::silent(());
            }
            _ => return Transition::silent(()),
        };
        if let Activity::Killing { stop_requested, .. } = &mut presentation.activity {
            *stop_requested = true;
            return Transition::silent(());
        }
        let changed = !presentation.activity.stop_requested();
        presentation.activity = Activity::Stopping;
        presentation.server_status = ServerStatus::Stopping;
        presentation.rcon_status = presentation.disconnected_rcon();
        Transition::new((), changed)
    }

    pub(super) fn kill(&mut self) -> Transition<KillAction> {
        let (channel, cancellation) = match &mut self.phase {
            Phase::Alive(alive) => {
                let presentation = &mut alive.presentation;
                if matches!(presentation.activity, Activity::Killing { .. }) {
                    return Transition::silent(KillAction::Pending);
                }
                presentation.activity = Activity::Killing {
                    stop_requested: presentation.activity.stop_requested(),
                    delivered: false,
                };
                return Transition::new(KillAction::Terminate(presentation.channel), true);
            }
            Phase::Draining(DrainingState {
                channel,
                cancellation: Some(cancellation),
                ..
            }) => (*channel, cancellation),
            Phase::Restarting(restarting) => (restarting.channel, &mut restarting.cancellation),
            _ => return Transition::silent(KillAction::AlreadyExited),
        };
        if cancellation.cancel() {
            Transition::silent(KillAction::Cancelled(channel))
        } else {
            Transition::silent(KillAction::AlreadyExited)
        }
    }

    pub(super) fn kill_delivered(&mut self) -> Transition<()> {
        let Phase::Alive(AliveState {
            presentation:
                Presentation {
                    activity: Activity::Killing { delivered, .. },
                    ..
                },
            ..
        }) = &mut self.phase
        else {
            unreachable!("kill was not requested for a live Java");
        };
        *delivered = true;
        Transition::silent(())
    }

    pub(super) fn reap(
        &mut self,
        exit: LaunchExit,
        exited_at: Instant,
        has_restart_rules: bool,
    ) -> Transition<()> {
        let Phase::Alive(AliveState {
            generation,
            presentation,
        }) = &self.phase
        else {
            unreachable!("only live Java can be reaped");
        };
        let killing = matches!(presentation.activity, Activity::Killing { .. });
        let reaped = Reaped {
            generation_id: generation.id,
            exit,
            killed_by_kacco: matches!(
                presentation.activity,
                Activity::Killing {
                    delivered: true,
                    ..
                }
            ),
            stop_requested: presentation.activity.stop_requested(),
            exited_at,
            started_at: generation.started_at,
        };
        self.phase = Phase::Draining(DrainingState {
            reaped,
            activity: presentation.activity.visible(),
            server_status: presentation.server_status,
            rcon_status: presentation.disconnected_rcon(),
            channel: presentation.channel,
            cancellation: (has_restart_rules && !killing).then_some(RestartCancellation::Pending),
        });
        Transition::silent(())
    }

    pub(super) fn reaped(&self) -> Reaped {
        let Phase::Draining(draining) = &self.phase else {
            unreachable!("drain observations require a reaped Java");
        };
        draining.reaped
    }

    /// Finalizes a draining generation, returning `true` if a restart was scheduled.
    pub(super) fn finish_drain(
        &mut self,
        reason: ExitReason,
        decision: RestartDecision,
        now: Instant,
    ) -> Transition<bool> {
        let Phase::Draining(draining) = &self.phase else {
            unreachable!("only a draining generation can be finalized");
        };
        let channel = draining.channel;
        let scheduled = match decision {
            RestartDecision::Restart {
                rule,
                delay,
                attempt,
            } if draining.cancellation == Some(RestartCancellation::Pending) => {
                self.phase = Phase::Restarting(RestartingState {
                    previous_generation_id: draining.reaped.generation_id,
                    previous_exit: reason,
                    rule,
                    attempt,
                    delay_ms: millis(delay),
                    deadline: now + delay,
                    cancellation: RestartCancellation::Pending,
                    channel,
                });
                true
            }
            _ => {
                self.phase = Phase::Exited { reason, channel };
                false
            }
        };
        Transition::new(scheduled, true)
    }

    pub(super) fn next_generation_id(&self) -> Option<u64> {
        match &self.phase {
            Phase::Restarting(restarting)
                if restarting.cancellation == RestartCancellation::Pending =>
            {
                Some(restarting.previous_generation_id + 1)
            }
            _ => None,
        }
    }

    pub(super) fn respawn(
        &mut self,
        generation: Generation<P>,
        rcon_ready: bool,
    ) -> Transition<bool> {
        let Phase::Restarting(restarting) = &self.phase else {
            unreachable!("only a scheduled restart can respawn");
        };
        if restarting.cancellation == RestartCancellation::Cancelled {
            self.end_restart();
            return Transition::new(false, true);
        }
        debug_assert_eq!(restarting.previous_generation_id + 1, generation.id);
        self.phase = Phase::Alive(AliveState::new(generation, rcon_ready));
        Transition::new(true, true)
    }

    pub(super) fn end_restart(&mut self) -> Transition<()> {
        let Phase::Restarting(restarting) = &mut self.phase else {
            unreachable!("only a scheduled restart can end");
        };
        let channel = restarting.channel;
        let reason = std::mem::replace(&mut restarting.previous_exit, ExitReason::Exited);
        self.phase = Phase::Exited { reason, channel };
        Transition::new((), true)
    }

    fn live_presentation(&mut self, generation: u64) -> Option<&mut Presentation> {
        match &mut self.phase {
            Phase::Alive(alive) if alive.generation.id == generation => {
                Some(&mut alive.presentation)
            }
            _ => None,
        }
    }
}

pub(super) struct Generation<P = ProcessTree> {
    id: u64,
    process: P,
    started_at: Instant,
    planned_game_port: Option<PlannedGamePortInfo>,
    rcon_config: RconEndpointConfig,
}

impl<P> Generation<P> {
    pub(super) fn new(
        id: u64,
        process: P,
        started_at: Instant,
        planned_game_port: Option<PlannedGamePortInfo>,
        rcon_config: RconEndpointConfig,
    ) -> Self {
        Self {
            id,
            process,
            started_at,
            planned_game_port,
            rcon_config,
        }
    }

    pub(super) fn process(&self) -> &P {
        &self.process
    }

    pub(super) fn uptime_ms(&self, now: Instant) -> u64 {
        millis(now.duration_since(self.started_at))
    }

    pub(super) fn endpoints(&self) -> (Option<PlannedGamePortInfo>, &RconEndpointConfig) {
        (self.planned_game_port, &self.rcon_config)
    }
}

enum Phase<P> {
    Alive(AliveState<P>),
    Draining(DrainingState),
    Restarting(RestartingState),
    Exited {
        reason: ExitReason,
        channel: Channel,
    },
}

struct AliveState<P> {
    generation: Generation<P>,
    presentation: Presentation,
}

impl<P> AliveState<P> {
    fn new(generation: Generation<P>, rcon_ready: bool) -> Self {
        Self {
            generation,
            presentation: Presentation {
                activity: Activity::Running,
                server_status: ServerStatus::StartingOrUnknown,
                rcon_status: if rcon_ready {
                    RconStatus::Unknown
                } else {
                    RconStatus::Unavailable
                },
                channel: Channel::Stdin,
            },
        }
    }
}

struct DrainingState {
    reaped: Reaped,
    activity: VisibleActivity,
    server_status: ServerStatus,
    rcon_status: RconStatus,
    channel: Channel,
    cancellation: Option<RestartCancellation>,
}

impl DrainingState {
    fn project(&self) -> (State, Channel) {
        (
            self.activity.project(self.server_status, self.rcon_status),
            self.channel,
        )
    }
}

#[derive(Clone, Copy)]
pub(super) struct Reaped {
    pub(super) generation_id: u64,
    pub(super) exit: LaunchExit,
    pub(super) killed_by_kacco: bool,
    pub(super) stop_requested: bool,
    pub(super) exited_at: Instant,
    pub(super) started_at: Instant,
}

struct RestartingState {
    previous_generation_id: u64,
    previous_exit: ExitReason,
    rule: String,
    attempt: u32,
    delay_ms: u64,
    deadline: Instant,
    cancellation: RestartCancellation,
    channel: Channel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RestartCancellation {
    Pending,
    Cancelled,
}

impl RestartCancellation {
    fn cancel(&mut self) -> bool {
        std::mem::replace(self, Self::Cancelled) == Self::Pending
    }
}

struct Presentation {
    activity: Activity,
    server_status: ServerStatus,
    rcon_status: RconStatus,
    channel: Channel,
}

impl Presentation {
    fn project(&self) -> (State, Channel) {
        (
            self.activity
                .visible()
                .project(self.server_status, self.rcon_status),
            self.channel,
        )
    }

    fn disconnected_rcon(&self) -> RconStatus {
        match self.rcon_status {
            RconStatus::Unavailable => RconStatus::Unavailable,
            RconStatus::Unknown | RconStatus::Connected => RconStatus::Unknown,
        }
    }
}

#[derive(Clone, Copy)]
enum Activity {
    Running,
    Stopping,
    Killing {
        stop_requested: bool,
        delivered: bool,
    },
}

impl Activity {
    fn visible(self) -> VisibleActivity {
        match self {
            Self::Running => VisibleActivity::Running,
            Self::Stopping => VisibleActivity::Stopping,
            Self::Killing { .. } => VisibleActivity::Killing,
        }
    }

    fn stop_requested(self) -> bool {
        matches!(
            self,
            Self::Stopping
                | Self::Killing {
                    stop_requested: true,
                    ..
                }
        )
    }
}

enum VisibleActivity {
    Running,
    Stopping,
    Killing,
}

impl VisibleActivity {
    fn project(&self, server_status: ServerStatus, rcon_status: RconStatus) -> State {
        match self {
            Self::Running => State::Running {
                server_status,
                rcon_status,
            },
            Self::Stopping => State::Stopping {
                server_status,
                rcon_status,
            },
            Self::Killing => State::Killing,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Work {
    Alive { kill_pending: bool },
    Draining { until: Instant },
    Restarting { deadline: Instant, cancelled: bool },
    Exited,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum CommandAction<P = ProcessTree> {
    Dispatch { generation: u64, process: P },
    Cancelled(Channel),
    Unavailable { channel: Channel, restarting: bool },
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum KillAction {
    Terminate(Channel),
    Cancelled(Channel),
    Pending,
    AlreadyExited,
}

pub(super) struct Transition<T> {
    pub(super) action: T,
    pub(super) changed: bool,
}

impl<T> Transition<T> {
    fn new(action: T, changed: bool) -> Self {
        Self { action, changed }
    }

    fn silent(action: T) -> Self {
        Self::new(action, false)
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::server::shim::PlannedPortSource;
    use std::num::NonZeroU16;

    fn generation(id: u64, started_at: Instant, port: u16) -> Generation<u32> {
        Generation::new(
            id,
            700 + id as u32,
            started_at,
            Some(PlannedGamePortInfo {
                port: NonZeroU16::new(port).unwrap(),
                source: PlannedPortSource::Properties,
            }),
            if id == 0 {
                RconEndpointConfig::Disabled
            } else {
                RconEndpointConfig::Configured {
                    host: "localhost".into(),
                    port: port + 1,
                    default_port: false,
                }
            },
        )
    }

    fn restart() -> RestartDecision {
        RestartDecision::Restart {
            rule: "retry".into(),
            delay: Duration::from_secs(3),
            attempt: 2,
        }
    }

    const TEST_PIPE_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

    fn machine(generation: Generation<u32>, rcon_ready: bool) -> StateMachine<u32> {
        StateMachine::with_pipe_drain_timeout(generation, rcon_ready, TEST_PIPE_DRAIN_TIMEOUT)
    }

    #[test]
    fn drain_keeps_legacy_projection_but_respawn_replaces_the_entire_generation() {
        let now = Instant::now();
        let mut machine = machine(generation(0, now, 25565), false);
        assert!(machine.observe_log(0, ServerStatusEvent::Done).changed);
        assert!(machine.observe_log(0, ServerStatusEvent::Stopping).changed);
        let running = State::Running {
            server_status: ServerStatus::Stopping,
            rcon_status: RconStatus::Unavailable,
        };
        assert_eq!(machine.project(now), (running.clone(), Channel::Stdin));
        assert!(!machine.reap(LaunchExit::Code(1), now, true).changed);
        assert_eq!(machine.project(now), (running, Channel::Stdin));
        assert!(machine.generation().is_none());
        assert!(machine.accepts_logs(0));
        assert_eq!(machine.probe(0), None);
        assert!(!machine.observe_log(0, ServerStatusEvent::Done).changed);
        assert!(
            matches!(machine.work(), Work::Draining { until } if until == now + TEST_PIPE_DRAIN_TIMEOUT)
        );

        let reason = ExitReason::from_launch_exit(LaunchExit::Code(1), false, vec![]);
        let scheduled = machine.finish_drain(reason.clone(), restart(), now);
        assert!(scheduled.action && scheduled.changed);
        assert!(machine.generation().is_none());
        assert!(!machine.accepts_logs(0));
        let next = now + Duration::from_secs(3);
        assert_eq!(
            machine.project(next - Duration::from_millis(1200)),
            (
                State::Restarting {
                    previous_exit: reason,
                    rule: "retry".into(),
                    attempt: 2,
                    delay_ms: 3000,
                    remaining_ms: 1200
                },
                Channel::Stdin,
            )
        );
        assert_eq!(
            machine.work(),
            Work::Restarting {
                deadline: next,
                cancelled: false
            }
        );
        let transition = machine.respawn(
            generation(machine.next_generation_id().unwrap(), next, 25570),
            true,
        );
        assert!(transition.action && transition.changed);
        let live = machine.generation().unwrap();
        assert_eq!((live.id, *live.process(), live.started_at), (1, 701, next));
        assert!(matches!(live.endpoints(), (
            Some(PlannedGamePortInfo { port, source: PlannedPortSource::Properties }),
            RconEndpointConfig::Configured { port: 25571, .. }
        ) if port.get() == 25570));
        assert!(!machine.accepts_logs(0));
        assert!(!machine.observe_log(0, ServerStatusEvent::Stopping).changed);
        assert!(!machine.rcon(0, true).changed);
        assert!(!machine.command_channel(0, Channel::Rcon).changed);
        assert_eq!(
            machine.project(next),
            (
                State::Running {
                    server_status: ServerStatus::StartingOrUnknown,
                    rcon_status: RconStatus::Unknown
                },
                Channel::Stdin,
            )
        );
    }

    #[test]
    fn graceful_stop_then_kill_is_monotonic_and_exit_classification_requires_delivery() {
        let now = Instant::now();
        for delivered in [false, true] {
            let mut machine = machine(generation(0, now, 25565), true);
            assert!(machine.rcon(0, true).changed);
            assert!(machine.command_channel(0, Channel::Rcon).changed);
            assert!(machine.begin_stop(0).changed);
            assert_eq!(
                machine.project(now),
                (
                    State::Stopping {
                        server_status: ServerStatus::Stopping,
                        rcon_status: RconStatus::Unknown
                    },
                    Channel::Rcon,
                )
            );
            assert!(!machine.rcon(0, true).changed);
            assert_eq!(machine.kill().action, KillAction::Terminate(Channel::Rcon));
            let repeated = machine.kill();
            assert_eq!(repeated.action, KillAction::Pending);
            assert!(!repeated.changed);
            if delivered {
                machine.kill_delivered();
                assert_eq!(
                    machine.work(),
                    Work::Alive {
                        kill_pending: false
                    }
                );
            }
            let exit = LaunchExit::Signal(9);
            machine.reap(exit, now, true);
            assert_eq!(machine.project(now), (State::Killing, Channel::Rcon));
            assert_eq!(machine.kill().action, KillAction::AlreadyExited);
            assert_eq!(
                machine.command(true).action,
                CommandAction::Unavailable {
                    channel: Channel::Rcon,
                    restarting: false,
                }
            );
            let reaped = machine.reaped();
            assert_eq!(reaped.killed_by_kacco, delivered);
            assert!(reaped.stop_requested);
            let reason = ExitReason::from_launch_exit(exit, reaped.killed_by_kacco, vec![]);
            assert!(!machine.finish_drain(reason.clone(), restart(), now).action);
            assert_eq!(
                machine.project(now),
                (State::Exited { reason }, Channel::Rcon)
            );
            assert_eq!(machine.kill().action, KillAction::AlreadyExited);
        }
    }

    #[test]
    fn drain_and_restart_cancellation_are_single_shot_including_a_racing_respawn() {
        let now = Instant::now();
        for restarting in [false, true] {
            for kill in [false, true] {
                let mut machine = machine(generation(0, now, 25565), true);
                machine.rcon(0, true);
                machine.reap(LaunchExit::Code(0), now, true);
                if restarting {
                    assert!(
                        machine
                            .finish_drain(ExitReason::Exited, restart(), now)
                            .action
                    );
                } else {
                    assert_eq!(
                        machine.project(now),
                        (
                            State::Running {
                                server_status: ServerStatus::StartingOrUnknown,
                                rcon_status: RconStatus::Unknown
                            },
                            Channel::Stdin,
                        )
                    );
                }
                let unavailable = CommandAction::Unavailable {
                    channel: Channel::Stdin,
                    restarting: true,
                };
                assert_eq!(machine.command(false).action, unavailable);
                if kill {
                    assert_eq!(machine.kill().action, KillAction::Cancelled(Channel::Stdin));
                } else {
                    assert_eq!(
                        machine.command(true).action,
                        CommandAction::Cancelled(Channel::Stdin)
                    );
                }
                assert_eq!(machine.command(true).action, unavailable);
                assert_eq!(machine.kill().action, KillAction::AlreadyExited);
                if restarting {
                    assert!(machine.next_generation_id().is_none());
                    let late_spawn = machine.respawn(generation(1, now, 25566), true);
                    assert!(!late_spawn.action && late_spawn.changed);
                } else {
                    assert!(
                        !machine
                            .finish_drain(ExitReason::Exited, restart(), now)
                            .action
                    );
                }
                assert_eq!(
                    machine.project(now),
                    (
                        State::Exited {
                            reason: ExitReason::Exited
                        },
                        Channel::Stdin
                    )
                );
                assert!(machine.generation().is_none());
            }
        }

        let mut no_policy = machine(generation(0, now, 25565), false);
        no_policy.reap(LaunchExit::Code(0), now, false);
        assert_eq!(
            no_policy.command(true).action,
            CommandAction::Unavailable {
                channel: Channel::Stdin,
                restarting: false
            }
        );
        assert_eq!(no_policy.kill().action, KillAction::AlreadyExited);
    }
}
