//! Output contract for auto-routed `mcpm info` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco::operations::info::WorkspaceInfoOutput;

use super::shared::snapshot;
use crate::{
    output::{self, ConsoleMode, ModeSpec, ToConsole, json::ToJson},
    server::RemoteInfo,
};

/// Supported output modes for `mcpm info` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for auto-routed `mcpm info` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) workspace: &'a WorkspaceInfoOutput,
    pub(crate) full_command: bool,
    pub(crate) remote: Option<&'a RemoteInfo>,
}

/// Stable JSON wire specifications for auto-routed `mcpm info`.
pub(crate) mod json {
    use crate::output::{
        json::JsonOutput,
        node::info as node_info,
        server::shared::snapshot,
        shared::workspace,
    };

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON payload for `mcpm info --json`, discriminated by `"domain"`.
        #[serde(untagged)]
        pub(crate) enum Info {
            Server {
                domain: enum {
                    "server" as Server,
                },
                #[serde(flatten)]
                server: snapshot::json::ServerSnapshot,
                remote: Option<workspace::json::Remote>,
            },
            Node(node_info::json::Info),
        }
    }

    impl JsonOutput for Info {}
}

impl ToJson for Output<'_> {
    type Spec = json::Info;

    fn to_json(&self) -> Self::Spec {
        match self.workspace {
            WorkspaceInfoOutput::Server(info) => json::Info::Server {
                domain: json::info::Domain::Server,
                server: info.to_json(),
                remote: self.remote.map(ToJson::to_json),
            },
            WorkspaceInfoOutput::Node(info) => {
                json::Info::Node(crate::output::node::info::to_json_spec(info, self.remote))
            }
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match self.workspace {
            WorkspaceInfoOutput::Server(info) => {
                snapshot::write_console(out, info, self.full_command, self.remote, mode)
            }
            WorkspaceInfoOutput::Node(info) => output::node::info::Output {
                node: info,
                full_command: self.full_command,
                remote: self.remote,
            }
            .to_console(out, mode),
        }
    }
}
