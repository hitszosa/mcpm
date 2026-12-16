//! Structured tracing capture with independent streaming subscriptions and stderr diagnostics.

use anyhow::{Result, ensure};
use kacco_exec::{
    operation::{Operation, StreamingOutput},
    service::control::{LogEvent, LogInput, LogRecord},
};
use std::{
    fmt::Write,
    sync::LazyLock,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::broadcast;
use tracing::{
    Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{
    Layer,
    filter::LevelFilter,
    layer::Context,
    prelude::*,
    registry::LookupSpan,
};

static LOG_HUB: LazyLock<broadcast::Sender<LogRecord>> =
    LazyLock::new(|| broadcast::channel(1024).0);

pub fn init(level: &str, ansi: bool) -> Result<()> {
    let filter = parse_level_filter(level)?;
    tracing_subscriber::registry()
        .with(Capture)
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(ansi)
                .with_writer(std::io::stderr)
                .with_filter(filter),
        )
        .try_init()
        .map_err(|error| anyhow::anyhow!("failed to initialize daemon logging: {error}"))
}

/// Link diagnostics go directly to its per-target log, including startup lifecycle events.
pub fn init_link(log: std::fs::File, level: &str, ansi: bool) -> Result<()> {
    let filter = parse_level_filter(level)?;
    tracing_subscriber::fmt()
        .with_ansi(ansi)
        .with_writer(std::sync::Mutex::new(log))
        .with_max_level(filter)
        .try_init()
        .map_err(|error| anyhow::anyhow!("failed to initialize link logging: {error}"))
}

fn parse_level_filter(level: &str) -> Result<LevelFilter> {
    match level.trim().to_ascii_lowercase().as_str() {
        "off" => Ok(LevelFilter::OFF),
        "error" => Ok(LevelFilter::ERROR),
        "warn" => Ok(LevelFilter::WARN),
        "info" => Ok(LevelFilter::INFO),
        "debug" => Ok(LevelFilter::DEBUG),
        "trace" => Ok(LevelFilter::TRACE),
        other => anyhow::bail!(
            "invalid log level {other:?}; expected off, error, warn, info, debug, or trace"
        ),
    }
}

pub struct Logs;
impl Operation for Logs {
    const ID: &'static str = "daemon.logs";
    type Input = LogInput;
    type Output = StreamingOutput<LogEvent>;
    async fn run(input: LogInput) -> Result<Self::Output> {
        let selected = input.level.to_ascii_uppercase();
        ensure!(
            matches!(
                selected.as_str(),
                "OFF" | "ERROR" | "WARN" | "INFO" | "DEBUG" | "TRACE"
            ),
            "invalid log level {}",
            input.level
        );
        let mut log_rx = LOG_HUB.subscribe();
        let mut broadcast_rx = kacco_exec::broadcast::subscribe();
        Ok(StreamingOutput::new(move |sender| async move {
            let mut broadcast_closed = false;
            let mut log_closed = false;
            loop {
                if broadcast_closed && log_closed {
                    return Ok(());
                }
                tokio::select! {
                    biased;
                    result = broadcast_rx.recv(), if !broadcast_closed => match result {
                        Ok(record) => sender.send(LogEvent::Broadcast(record)).await?,
                        Err(broadcast::error::RecvError::Lagged(count)) => {
                            sender
                                .send(LogEvent::Log(LogRecord {
                                    timestamp: timestamp(),
                                    level: "WARN".into(),
                                    target: module_path!().into(),
                                    message: format!(
                                        "{count} remote broadcast records expired before delivery"
                                    ),
                                }))
                                .await?;
                        }
                        Err(broadcast::error::RecvError::Closed) => {
                            broadcast_closed = true;
                        }
                    },
                    result = log_rx.recv(), if !log_closed => match result {
                        Ok(record) if rank(&record.level) <= rank(&selected) => {
                            sender.send(LogEvent::Log(record)).await?
                        }
                        Ok(_) => {}
                        Err(broadcast::error::RecvError::Lagged(count)) => {
                            sender
                                .send(LogEvent::Log(LogRecord {
                                    timestamp: timestamp(),
                                    level: "WARN".into(),
                                    target: module_path!().into(),
                                    message: format!(
                                        "{count} remote log records expired before delivery"
                                    ),
                                }))
                                .await?;
                        }
                        Err(broadcast::error::RecvError::Closed) => {
                            log_closed = true;
                        }
                    },
                }
            }
        }))
    }
}

fn rank(level: &str) -> u8 {
    match level {
        "OFF" => 0,
        "ERROR" => 1,
        "WARN" => 2,
        "INFO" => 3,
        "DEBUG" => 4,
        _ => 5,
    }
}
fn timestamp() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}

struct Capture;
impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Capture {
    fn on_event(&self, event: &tracing::Event<'_>, context: Context<'_, S>) {
        if LOG_HUB.receiver_count() == 0 {
            return;
        }
        let mut fields = Fields(String::new());
        event.record(&mut fields);
        if let Some(scope) = context.event_scope(event) {
            for span in scope.from_root() {
                let _ = write!(fields.0, " [{}]", span.name());
            }
        }
        let _ = LOG_HUB.send(LogRecord {
            timestamp: timestamp(),
            level: event.metadata().level().as_str().into(),
            target: event.metadata().target().into(),
            message: fields.0,
        });
    }
}
struct Fields(String);
impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = write!(self.0, " {}={value:?}", field.name());
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.0.push_str(value);
        } else {
            let _ = write!(self.0, " {}={value}", field.name());
        }
    }
}

#[cfg(test)]
mod tests {
    use kacco_exec::service::control::{BroadcastLevel, BroadcastRecord, LogEvent, LogInput};
    use kacco_rich::rich;

    use super::{LOG_HUB, LogRecord, Logs, Operation};

    #[tokio::test]
    async fn broadcast_survives_log_hub_overflow_even_when_level_off() {
        let mut stream = Logs::run(LogInput {
            level: "off".into(),
        })
        .await
        .expect("logs operation should accept level=off");

        // Overflow LOG_HUB (>1024 records) so log_rx enters RecvError::Lagged.
        for index in 0..1100 {
            let _ = LOG_HUB.send(LogRecord {
                timestamp: index.to_string(),
                level: "INFO".into(),
                target: "kaccod::tests".into(),
                message: format!("noise {index}"),
            });
        }

        let expected = BroadcastRecord {
            key: Some("mirror:overflow-test".into()),
            level: BroadcastLevel::Warning,
            message: rich!("Primary mirror failed; switched to `backup.example`."),
        };
        kacco_exec::broadcast::emit(expected.clone());

        let first = stream
            .next()
            .await
            .expect("stream should yield an event")
            .expect("broadcast event should succeed");
        match first {
            LogEvent::Broadcast(actual) => assert_eq!(actual, expected),
            LogEvent::Log(other) => panic!("expected broadcast before log lag, got {other:?}"),
        }

        let second = stream
            .next()
            .await
            .expect("stream should remain open after broadcast")
            .expect("lag warning should succeed");
        match second {
            LogEvent::Log(record) => assert!(
                record.message.contains("expired before delivery"),
                "expected log lag warning, got: {}",
                record.message
            ),
            LogEvent::Broadcast(other) => panic!("unexpected second broadcast: {other:?}"),
        }
    }
}
