//! Pure Java lifecycle transitions, generation ownership, and typed domain projection for shim IPC.

use std::time::{Duration, Instant};

use kacco_lib::local::managed::{
    log::ServerStatusEvent,
    process::{LaunchExit, ProcessTree},
    restart::RestartDecision,
};

use super::{
    Channel, ExitReason, NodeStage, RconStatus, RuntimeState, ServerStage, State,
    configuration::GenerationEndpoints,
};

/// Initial domain-scoped presentation parameters for a newly spawned generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DomainInit {
    Server { rcon_ready: bool },
    Node,
}

pub(super) struct StateMachine<P = ProcessTree> {
    phase: Phase<P>,
    pipe_drain_timeout: Duration,
}

impl<P: Clone> StateMachine<P> {
    pub(super) fn with_pipe_drain_timeout(
        generation: Generation<P>,
        initial: DomainInit,
        pipe_drain_timeout: Duration,
    ) -> Self {
        Self {
            phase: Phase::Alive(AliveState::new(generation, initial)),
            pipe_drain_timeout,
        }
    }

    pub(super) fn generation(&self) -> Option<&Generation<P>> {
        match &self.phase {
            Phase::Alive(alive) => Some(&alive.generation),
            _ => None,
        }
    }

    pub(super) fn generation_mut(&mut self) -> Option<&mut Generation<P>> {
        match &mut self.phase {
            Phase::Alive(alive) => Some(&mut alive.generation),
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
            Phase::Exited {
                reason, channel, ..
            } => (
                State::Exited {
                    reason: reason.clone(),
                },
                *channel,
            ),
        }
    }

    pub(super) fn graceful_shutdown_triggered(&self) -> bool {
        matches!(
            self.phase,
            Phase::Exited {
                graceful_shutdown: true,
                ..
            }
        )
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
                cancelled: restarting.cancellation.is_cancelled(),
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
        if matches!(presentation.activity, Activity::Killing { .. }) {
            return Transition::silent(());
        }
        let changed = presentation.domain.observe_log(event);
        Transition::new((), changed)
    }

    /// Returns the live Java process handle while RCON probing is permitted for `generation`.
    pub(super) fn probe(&self, generation: u64) -> Option<P> {
        match &self.phase {
            Phase::Alive(alive)
                if alive.generation.id == generation
                    && matches!(alive.presentation.activity, Activity::Running)
                    && matches!(alive.presentation.domain, DomainPresentation::Server { .. }) =>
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
        if matches!(presentation.activity, Activity::Killing { .. }) {
            return Transition::silent(());
        }
        let changed = presentation
            .domain
            .set_rcon(connected, presentation.activity.stop_requested());
        Transition::new((), changed)
    }

    pub(super) fn command_channel(&mut self, generation: u64, channel: Channel) -> Transition<()> {
        let domain = match &mut self.phase {
            Phase::Alive(alive) if alive.generation.id == generation => {
                &mut alive.presentation.domain
            }
            // Let the last in-flight command publish its effective channel for the same run.
            Phase::Draining(draining) if draining.reaped.generation_id == generation => {
                &mut draining.domain
            }
            _ => return Transition::silent(()),
        };
        Transition::new((), domain.set_channel(channel))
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
                domain,
                cancellation: Some(cancellation),
                ..
            }) => (domain.channel(), cancellation),
            Phase::Restarting(restarting) => (restarting.channel, &mut restarting.cancellation),
            Phase::Draining(draining) => {
                return Transition::silent(CommandAction::Unavailable {
                    channel: draining.domain.channel(),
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
        if allow_cancel && cancellation.cancel_by_stop() {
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
                if let Some(cancellation) = &mut draining.cancellation {
                    cancellation.cancel_by_stop();
                }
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
        presentation.domain.begin_stop();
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
                return Transition::new(
                    KillAction::Terminate(presentation.domain.channel()),
                    true,
                );
            }
            Phase::Draining(DrainingState {
                domain,
                cancellation: Some(cancellation),
                ..
            }) => (domain.channel(), cancellation),
            Phase::Restarting(restarting) => (restarting.channel, &mut restarting.cancellation),
            _ => return Transition::silent(KillAction::AlreadyExited),
        };
        if cancellation.cancel_by_kill() {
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
        let stop_requested = presentation.activity.stop_requested();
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
            stop_requested,
            exited_at,
            started_at: generation.started_at,
        };
        self.phase = Phase::Draining(DrainingState {
            reaped,
            activity: presentation.activity.visible(),
            domain: presentation.domain.disconnected(),
            // Explicit stop or kill suppresses any scheduled auto-restart for this generation.
            cancellation: (has_restart_rules && !killing && !stop_requested)
                .then_some(RestartCancellation::Pending),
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
        let channel = draining.domain.channel();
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
                let cancelled_by_stop = draining
                    .cancellation
                    .is_some_and(RestartCancellation::is_cancelled_by_stop);
                let stopped_gracefully = draining.reaped.stop_requested
                    && !draining.reaped.killed_by_kacco
                    && !matches!(draining.activity, VisibleActivity::Killing)
                    && matches!(reason, ExitReason::Exited);
                self.phase = Phase::Exited {
                    reason,
                    channel,
                    graceful_shutdown: cancelled_by_stop || stopped_gracefully,
                };
                false
            }
        };
        Transition::new(scheduled, true)
    }

    pub(super) fn next_generation_id(&self) -> Option<u64> {
        match &self.phase {
            Phase::Restarting(restarting) if !restarting.cancellation.is_cancelled() => {
                Some(restarting.previous_generation_id + 1)
            }
            _ => None,
        }
    }

    pub(super) fn respawn(
        &mut self,
        generation: Generation<P>,
        initial: DomainInit,
    ) -> Transition<bool> {
        let Phase::Restarting(restarting) = &self.phase else {
            unreachable!("only a scheduled restart can respawn");
        };
        if restarting.cancellation.is_cancelled() {
            self.end_restart();
            return Transition::new(false, true);
        }
        debug_assert_eq!(restarting.previous_generation_id + 1, generation.id);
        self.phase = Phase::Alive(AliveState::new(generation, initial));
        Transition::new(true, true)
    }

    pub(super) fn end_restart(&mut self) -> Transition<()> {
        let Phase::Restarting(restarting) = &mut self.phase else {
            unreachable!("only a scheduled restart can end");
        };
        let channel = restarting.channel;
        let graceful_shutdown = restarting.cancellation.is_cancelled_by_stop();
        let reason = std::mem::replace(&mut restarting.previous_exit, ExitReason::Exited);
        self.phase = Phase::Exited {
            reason,
            channel,
            graceful_shutdown,
        };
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
    endpoints: GenerationEndpoints,
}

impl<P> Generation<P> {
    pub(super) fn new(
        id: u64,
        process: P,
        started_at: Instant,
        endpoints: GenerationEndpoints,
    ) -> Self {
        Self {
            id,
            process,
            started_at,
            endpoints,
        }
    }

    pub(super) fn id(&self) -> u64 {
        self.id
    }

    pub(super) fn process(&self) -> &P {
        &self.process
    }

    pub(super) fn uptime_ms(&self, now: Instant) -> u64 {
        millis(now.duration_since(self.started_at))
    }

    pub(super) fn endpoints(&self) -> &GenerationEndpoints {
        &self.endpoints
    }

    pub(super) fn endpoints_mut(&mut self) -> &mut GenerationEndpoints {
        &mut self.endpoints
    }
}

enum Phase<P> {
    Alive(AliveState<P>),
    Draining(DrainingState),
    Restarting(RestartingState),
    Exited {
        reason: ExitReason,
        channel: Channel,
        graceful_shutdown: bool,
    },
}

struct AliveState<P> {
    generation: Generation<P>,
    presentation: Presentation,
}

impl<P> AliveState<P> {
    fn new(generation: Generation<P>, initial: DomainInit) -> Self {
        Self {
            generation,
            presentation: Presentation {
                activity: Activity::Running,
                domain: DomainPresentation::new(initial),
            },
        }
    }
}

struct DrainingState {
    reaped: Reaped,
    activity: VisibleActivity,
    domain: DomainPresentation,
    cancellation: Option<RestartCancellation>,
}

impl DrainingState {
    fn project(&self) -> (State, Channel) {
        (
            self.activity.project(self.domain.runtime_state()),
            self.domain.channel(),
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
    CancelledByStop,
    CancelledByKill,
}

impl RestartCancellation {
    fn cancel_by_stop(&mut self) -> bool {
        if *self == Self::Pending {
            *self = Self::CancelledByStop;
            true
        } else {
            false
        }
    }

    fn cancel_by_kill(&mut self) -> bool {
        if *self == Self::Pending {
            *self = Self::CancelledByKill;
            true
        } else {
            false
        }
    }

    fn is_cancelled(self) -> bool {
        !matches!(self, Self::Pending)
    }

    fn is_cancelled_by_stop(self) -> bool {
        matches!(self, Self::CancelledByStop)
    }
}

#[derive(Clone, Copy)]
enum DomainPresentation {
    Server {
        stage: ServerStage,
        rcon: RconStatus,
        channel: Channel,
    },
    Node {
        stage: NodeStage,
    },
}

impl DomainPresentation {
    fn new(initial: DomainInit) -> Self {
        match initial {
            DomainInit::Server { rcon_ready } => Self::Server {
                stage: ServerStage::StartingOrUnknown,
                rcon: if rcon_ready {
                    RconStatus::Unknown
                } else {
                    RconStatus::Unavailable
                },
                channel: Channel::Stdin,
            },
            DomainInit::Node => Self::Node {
                stage: NodeStage::Starting,
            },
        }
    }

    fn channel(self) -> Channel {
        match self {
            Self::Server { channel, .. } => channel,
            Self::Node { .. } => Channel::Stdin,
        }
    }

    fn runtime_state(self) -> RuntimeState {
        match self {
            Self::Server { stage, rcon, .. } => RuntimeState::Server { stage, rcon },
            Self::Node { stage } => RuntimeState::Node { stage },
        }
    }

    fn observe_log(&mut self, event: ServerStatusEvent) -> bool {
        match self {
            Self::Server { stage, .. } => {
                if *stage == ServerStage::Stopping {
                    return false;
                }
                let current = *stage;
                let next = match (current, event) {
                    (
                        ServerStage::Done,
                        ServerStatusEvent::GeneratingChunks(_) | ServerStatusEvent::Done,
                    ) => current,
                    (_, ServerStatusEvent::GeneratingChunks(progress)) => {
                        ServerStage::GeneratingChunks(progress)
                    }
                    (_, ServerStatusEvent::Done) => ServerStage::Done,
                    (_, ServerStatusEvent::Stopping) => ServerStage::Stopping,
                };
                *stage = next;
                next != current
            }
            Self::Node { stage } => {
                if *stage == NodeStage::Stopping {
                    return false;
                }
                let current = *stage;
                let next = match (current, event) {
                    (_, ServerStatusEvent::GeneratingChunks(_)) => current,
                    (NodeStage::Done, ServerStatusEvent::Done) => current,
                    (_, ServerStatusEvent::Done) => NodeStage::Done,
                    (_, ServerStatusEvent::Stopping) => NodeStage::Stopping,
                };
                *stage = next;
                next != current
            }
        }
    }

    fn begin_stop(&mut self) {
        match self {
            Self::Server { stage, rcon, .. } => {
                *stage = ServerStage::Stopping;
                *rcon = disconnect_rcon(*rcon);
            }
            Self::Node { stage } => {
                *stage = NodeStage::Stopping;
            }
        }
    }

    fn disconnected(self) -> Self {
        match self {
            Self::Server {
                stage,
                rcon,
                channel,
            } => Self::Server {
                stage,
                rcon: disconnect_rcon(rcon),
                channel,
            },
            Self::Node { stage } => Self::Node { stage },
        }
    }

    fn set_rcon(&mut self, connected: bool, stop_requested: bool) -> bool {
        let Self::Server { rcon, .. } = self else {
            return false;
        };
        if *rcon == RconStatus::Unavailable {
            return false;
        }
        let current = *rcon;
        let target = if connected && !stop_requested {
            RconStatus::Connected
        } else {
            RconStatus::Unknown
        };
        *rcon = target;
        current != target
    }

    fn set_channel(&mut self, next: Channel) -> bool {
        let Self::Server { channel, .. } = self else {
            return false;
        };
        let changed = *channel != next;
        *channel = next;
        changed
    }
}

fn disconnect_rcon(rcon: RconStatus) -> RconStatus {
    match rcon {
        RconStatus::Unavailable => RconStatus::Unavailable,
        RconStatus::Unknown | RconStatus::Connected => RconStatus::Unknown,
    }
}

struct Presentation {
    activity: Activity,
    domain: DomainPresentation,
}

impl Presentation {
    fn project(&self) -> (State, Channel) {
        (
            self.activity
                .visible()
                .project(self.domain.runtime_state()),
            self.domain.channel(),
        )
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
    fn project(&self, runtime: RuntimeState) -> State {
        match self {
            Self::Running => State::Running { runtime },
            Self::Stopping => State::Stopping { runtime },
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
    use std::num::NonZeroU16;

    use kacco_lib::local::mc::server::properties::RconEndpointConfig;

    use super::*;
    use crate::operations::shim::{NodePortSource, PlannedPort, ServerPortSource};

    fn server_generation(id: u64, started_at: Instant, port: u16) -> Generation<u32> {
        Generation::new(
            id,
            700 + id as u32,
            started_at,
            GenerationEndpoints::Server {
                game_port: Some(PlannedPort {
                    port: NonZeroU16::new(port).unwrap(),
                    source: ServerPortSource::Properties,
                }),
                rcon_config: if id == 0 {
                    RconEndpointConfig::Disabled
                } else {
                    RconEndpointConfig::Configured {
                        host: "localhost".into(),
                        port: port + 1,
                        default_port: false,
                    }
                },
            },
        )
    }

    fn node_generation(id: u64, started_at: Instant, port: Option<u16>) -> Generation<u32> {
        Generation::new(
            id,
            900 + id as u32,
            started_at,
            GenerationEndpoints::Node {
                proxy_port: port.map(|value| PlannedPort {
                    port: NonZeroU16::new(value).unwrap(),
                    source: NodePortSource::VelocityToml,
                }),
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

    fn server_machine(generation: Generation<u32>, rcon_ready: bool) -> StateMachine<u32> {
        StateMachine::with_pipe_drain_timeout(
            generation,
            DomainInit::Server { rcon_ready },
            TEST_PIPE_DRAIN_TIMEOUT,
        )
    }

    fn node_machine(generation: Generation<u32>) -> StateMachine<u32> {
        StateMachine::with_pipe_drain_timeout(generation, DomainInit::Node, TEST_PIPE_DRAIN_TIMEOUT)
    }

    #[test]
    fn drain_keeps_projection_but_respawn_replaces_the_entire_generation() {
        let now = Instant::now();
        let mut machine = server_machine(server_generation(0, now, 25565), false);
        assert!(machine.observe_log(0, ServerStatusEvent::Done).changed);
        assert!(machine.observe_log(0, ServerStatusEvent::Stopping).changed);
        let running = State::Running {
            runtime: RuntimeState::Server {
                stage: ServerStage::Stopping,
                rcon: RconStatus::Unavailable,
            },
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
            server_generation(machine.next_generation_id().unwrap(), next, 25570),
            DomainInit::Server { rcon_ready: true },
        );
        assert!(transition.action && transition.changed);
        let live = machine.generation().unwrap();
        assert_eq!((live.id, *live.process(), live.started_at), (1, 701, next));
        assert!(matches!(
            live.endpoints(),
            GenerationEndpoints::Server {
                game_port: Some(PlannedPort { port, source: ServerPortSource::Properties }),
                rcon_config: RconEndpointConfig::Configured { port: 25571, .. },
            } if port.get() == 25570
        ));
        assert!(!machine.accepts_logs(0));
        assert!(!machine.observe_log(0, ServerStatusEvent::Stopping).changed);
        assert!(!machine.rcon(0, true).changed);
        assert!(!machine.command_channel(0, Channel::Rcon).changed);
        assert_eq!(
            machine.project(next),
            (
                State::Running {
                    runtime: RuntimeState::Server {
                        stage: ServerStage::StartingOrUnknown,
                        rcon: RconStatus::Unknown,
                    },
                },
                Channel::Stdin,
            )
        );
    }

    #[test]
    fn graceful_stop_then_kill_is_monotonic_and_exit_classification_requires_delivery() {
        let now = Instant::now();
        for delivered in [false, true] {
            let mut machine = server_machine(server_generation(0, now, 25565), true);
            assert!(machine.rcon(0, true).changed);
            assert!(machine.command_channel(0, Channel::Rcon).changed);
            assert!(machine.begin_stop(0).changed);
            assert_eq!(
                machine.project(now),
                (
                    State::Stopping {
                        runtime: RuntimeState::Server {
                            stage: ServerStage::Stopping,
                            rcon: RconStatus::Unknown,
                        },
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
                let mut machine = server_machine(server_generation(0, now, 25565), true);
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
                                runtime: RuntimeState::Server {
                                    stage: ServerStage::StartingOrUnknown,
                                    rcon: RconStatus::Unknown,
                                },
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
                    let late_spawn = machine.respawn(
                        server_generation(1, now, 25566),
                        DomainInit::Server { rcon_ready: true },
                    );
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

        let mut no_policy = server_machine(server_generation(0, now, 25565), false);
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

    #[test]
    fn node_domain_tracks_node_stage_and_disables_rcon_probing_and_channel_switching() {
        let now = Instant::now();
        let mut machine = node_machine(node_generation(0, now, None));
        assert_eq!(machine.probe(0), None);
        assert!(!machine.rcon(0, true).changed);
        assert!(!machine.command_channel(0, Channel::Rcon).changed);
        assert!(!machine.observe_log(0, ServerStatusEvent::GeneratingChunks(50)).changed);
        assert_eq!(
            machine.project(now),
            (
                State::Running {
                    runtime: RuntimeState::Node {
                        stage: NodeStage::Starting,
                    },
                },
                Channel::Stdin,
            )
        );
        assert!(machine.observe_log(0, ServerStatusEvent::Done).changed);
        assert_eq!(
            machine.project(now),
            (
                State::Running {
                    runtime: RuntimeState::Node {
                        stage: NodeStage::Done,
                    },
                },
                Channel::Stdin,
            )
        );
        assert!(machine.begin_stop(0).changed);
        assert_eq!(
            machine.project(now),
            (
                State::Stopping {
                    runtime: RuntimeState::Node {
                        stage: NodeStage::Stopping,
                    },
                },
                Channel::Stdin,
            )
        );
    }

    #[test]
    fn graceful_shutdown_flag_matches_only_stop_driven_or_stop_cancelled_exits() {
        let now = Instant::now();

        let no_restart = || RestartDecision::Stop { matched_rule: None };

        // 1. Graceful stop -> exit code 0 => true.
        let mut stopped = node_machine(node_generation(0, now, Some(25577)));
        stopped.begin_stop(0);
        stopped.reap(LaunchExit::Code(0), now, false);
        stopped.finish_drain(ExitReason::Exited, no_restart(), now);
        assert!(stopped.graceful_shutdown_triggered());

        // 2. Graceful stop escalated to kill => false.
        let mut escalated = node_machine(node_generation(0, now, Some(25577)));
        escalated.begin_stop(0);
        escalated.kill();
        escalated.kill_delivered();
        escalated.reap(LaunchExit::Signal(9), now, false);
        let reason = ExitReason::from_launch_exit(LaunchExit::Signal(9), true, vec![]);
        escalated.finish_drain(reason, no_restart(), now);
        assert!(!escalated.graceful_shutdown_triggered());

        // 3. External SIGKILL (KilledByUser) and unrequested crash => false.
        for (exit, reason) in [
            (LaunchExit::Signal(9), ExitReason::KilledByUser),
            (
                LaunchExit::Code(1),
                ExitReason::Crashed {
                    code: 1,
                    crash_reports: vec![],
                },
            ),
        ] {
            let mut m = node_machine(node_generation(0, now, Some(25577)));
            m.reap(exit, now, false);
            m.finish_drain(reason, no_restart(), now);
            assert!(!m.graceful_shutdown_triggered());
        }

        // 4. Pending Restarting cancelled by @stop => true; cancelled by @kill => false; failed respawn => false.
        for (cancel_mode, expected) in [("stop", true), ("kill", false), ("none", false)] {
            let mut m = node_machine(node_generation(0, now, Some(25577)));
            m.reap(LaunchExit::Code(1), now, true);
            let reason = ExitReason::Crashed {
                code: 1,
                crash_reports: vec![],
            };
            assert!(m.finish_drain(reason, restart(), now).action);
            match cancel_mode {
                "stop" => assert_eq!(
                    m.command(true).action,
                    CommandAction::Cancelled(Channel::Stdin)
                ),
                "kill" => assert_eq!(m.kill().action, KillAction::Cancelled(Channel::Stdin)),
                _ => {}
            }
            m.end_restart();
            assert_eq!(
                m.graceful_shutdown_triggered(),
                expected,
                "restarting cancel_mode={cancel_mode}"
            );
        }

        // 5. Draining cancelled by @stop => true; cancelled by @kill => false.
        for (cancel_mode, expected) in [("stop", true), ("kill", false)] {
            let mut m = node_machine(node_generation(0, now, Some(25577)));
            m.reap(LaunchExit::Code(1), now, true);
            match cancel_mode {
                "stop" => assert_eq!(
                    m.command(true).action,
                    CommandAction::Cancelled(Channel::Stdin)
                ),
                "kill" => assert_eq!(m.kill().action, KillAction::Cancelled(Channel::Stdin)),
                _ => unreachable!(),
            }
            let reason = ExitReason::Crashed {
                code: 1,
                crash_reports: vec![],
            };
            assert!(!m.finish_drain(reason, restart(), now).action);
            assert_eq!(
                m.graceful_shutdown_triggered(),
                expected,
                "draining cancel_mode={cancel_mode}"
            );
        }
    }

    #[test]
    fn explicit_stop_suppresses_auto_restart_before_reap_and_during_drain() {
        let now = Instant::now();
        let crash_reason = ExitReason::Crashed {
            code: 1,
            crash_reports: vec![],
        };

        // 1. Server already in State::Stopping (via @stop / mcpm stop / console stop) exits cleanly
        //    or crashes during shutdown -> never enters Restarting even if a rule would match.
        for (exit, reason, expected_graceful) in [
            (LaunchExit::Code(0), ExitReason::Exited, true),
            (LaunchExit::Code(1), crash_reason.clone(), false),
        ] {
            let mut m = server_machine(server_generation(0, now, 25565), true);
            assert!(m.begin_stop(0).changed);
            m.reap(exit, now, true);
            assert!(
                !m.finish_drain(reason.clone(), restart(), now).action,
                "explicit stop must suppress auto-restart"
            );
            assert_eq!(
                m.project(now),
                (State::Exited { reason }, Channel::Stdin)
            );
            assert_eq!(m.graceful_shutdown_triggered(), expected_graceful);
        }

        // 2. Late stop arriving while Draining cancels any pending restart before finish_drain.
        let mut draining = server_machine(server_generation(0, now, 25565), true);
        draining.reap(LaunchExit::Code(1), now, true);
        draining.begin_stop(0);
        assert!(
            !draining
                .finish_drain(crash_reason.clone(), restart(), now)
                .action,
            "stop arriving during drain must cancel pending auto-restart"
        );
        assert_eq!(
            draining.project(now),
            (
                State::Exited {
                    reason: crash_reason,
                },
                Channel::Stdin
            )
        );
        assert!(draining.graceful_shutdown_triggered());
    }
}
