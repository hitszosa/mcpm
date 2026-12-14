//! Output contract for `debug lock server` (`Console` and NDJSON `JSON`).

use std::{
    io::{self, Write},
    path::Path,
};

use kacco::operations::debug::lock::{ServerLockMode, ServerLockName};
use kacco_rich::rich;

use crate::{
    display::{
        rich::line,
        style::{OutputStyle, text},
    },
    output::{
        ConsoleMode, ModeSpec, OutputFormat, StableLabel, ToConsole, ToJson, console_mode,
        json as json_out,
    },
};

/// Supported output modes for `debug lock server` (`Console` on TTY and non-TTY; explicit NDJSON `JSON`).
pub(crate) const SERVER_MODE: ModeSpec = ModeSpec::console_json();

impl StableLabel for ServerLockName {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Running => "running",
        }
    }
}

impl StableLabel for ServerLockMode {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Exclusive => "exclusive",
        }
    }
}

/// Phase emitted by `debug lock server`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LockEventKind {
    Acquired,
    Released,
}

/// Unified streaming event model for `debug lock server`.
pub(crate) struct ServerLockEventOutput<'a> {
    pub(crate) event: LockEventKind,
    pub(crate) name: ServerLockName,
    pub(crate) mode: ServerLockMode,
    pub(crate) path: &'a Path,
}

/// Stable NDJSON wire specifications for `debug lock server --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Single NDJSON line emitted on lock acquisition and release by `debug lock server --json`.
        pub(crate) struct ServerLockEvent {
            event: #[serde(rename_all = "snake_case")] enum {
                Acquired,
                Released,
            },
            name: #[serde(rename_all = "snake_case")] enum {
                Server,
                Running,
            },
            mode: #[serde(rename_all = "snake_case")] enum {
                Shared,
                Exclusive,
            },
            path: String,
        }
    }

    impl JsonOutput for ServerLockEvent {}
}

impl ToJson for ServerLockEventOutput<'_> {
    type Spec = json::ServerLockEvent;

    fn to_json(&self) -> Self::Spec {
        use json::server_lock_event::{Event, Mode, Name};

        let event = match self.event {
            LockEventKind::Acquired => Event::Acquired,
            LockEventKind::Released => Event::Released,
        };
        let name = match self.name {
            ServerLockName::Server => Name::Server,
            ServerLockName::Running => Name::Running,
        };
        let mode = match self.mode {
            ServerLockMode::Shared => Mode::Shared,
            ServerLockMode::Exclusive => Mode::Exclusive,
        };
        json::ServerLockEvent {
            event,
            name,
            mode,
            path: self.path.to_string_lossy().into_owned(),
        }
    }
}

impl ToConsole for ServerLockEventOutput<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let lock_mode = self.mode.stable_label();
        let lock_name = self.name.stable_label();
        let path_str = self.path.to_string_lossy();
        match mode {
            ConsoleMode::Plain => match self.event {
                LockEventKind::Acquired => {
                    writeln!(
                        out,
                        "acquired {lock_mode} {lock_name} lock: {}",
                        text(&path_str)
                    )
                }
                LockEventKind::Released => {
                    writeln!(
                        out,
                        "released {lock_mode} {lock_name} lock: {}",
                        text(&path_str)
                    )
                }
            },
            ConsoleMode::Interactive => {
                let style = OutputStyle::new();
                let path_display = self.path.display();
                match self.event {
                    LockEventKind::Acquired => {
                        writeln!(
                            out,
                            "{}",
                            line(
                                &rich!(
                                    "[Acquired](success) [{lock_mode}](secondary) [{lock_name}](primary) lock: `{path_display}`"
                                ),
                                &style,
                            )
                        )?;
                        writeln!(
                            out,
                            "{}",
                            line(&rich!("[Press Ctrl+C to release](muted)"), &style)
                        )
                    }
                    LockEventKind::Released => writeln!(
                        out,
                        "{}",
                        line(&rich!("[Released](success) lock: `{path_display}`"), &style)
                    ),
                }
            }
        }
    }
}

/// Writes one lock lifecycle event in `Console` or NDJSON `JSON` mode and flushes immediately.
pub(crate) fn write_server_event(
    out: &mut impl Write,
    event: &ServerLockEventOutput<'_>,
    format: OutputFormat,
) -> io::Result<()> {
    match format {
        OutputFormat::Console => {
            event.to_console(out, console_mode())?;
            out.flush()
        }
        OutputFormat::Json => json_out::write_event(out, &event.to_json()),
        OutputFormat::Tsv | OutputFormat::Tui => {
            unreachable!("debug lock server does not support {format:?}")
        }
    }
}
