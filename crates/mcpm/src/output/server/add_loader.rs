//! Output contract for `mcpm add-loader` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco::operations::server::info::ServerInfo;
use kacco_rich::rich;

use super::shared::snapshot;
use crate::{
    display::{console::ConsoleWriter, rich::block, style::OutputStyle},
    output::{ConsoleMode, ModeSpec, ToConsole, json::ToJson},
    server::RemoteInfo,
};

/// Supported output modes for `mcpm add-loader` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mcpm add-loader` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) server: &'a ServerInfo,
    pub(crate) full_command: bool,
    pub(crate) notices: &'a [String],
    pub(crate) remote: Option<&'a RemoteInfo>,
}

/// Stable JSON wire specifications for `mcpm add-loader`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, server::shared::snapshot, shared::workspace};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm add-loader --json`.
        pub(crate) struct AddLoader {
            server: snapshot::json::ServerSnapshot,
            notices: [String],
            remote: Option<workspace::json::Remote>,
        }
    }

    impl JsonOutput for AddLoader {}
}

impl ToJson for Output<'_> {
    type Spec = json::AddLoader;

    fn to_json(&self) -> Self::Spec {
        json::AddLoader {
            server: self.server.to_json(),
            notices: self.notices.to_vec(),
            remote: self.remote.map(ToJson::to_json),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        snapshot::write_console(out, self.server, self.full_command, self.remote, mode)?;
        let mut output = ConsoleWriter::new(out);
        if mode == ConsoleMode::Plain {
            return writeln!(output, "Status: loader_installed");
        }
        writeln!(output)?;
        block(
            &mut output,
            &rich!("[Loader installed successfully.](success)"),
            &OutputStyle::new(),
        )
    }
}
