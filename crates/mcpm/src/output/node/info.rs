//! Output contract for `mcpm node info` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco::operations::node::info::NodeInfo;

use super::shared as snapshot;
use crate::{
    output::{ConsoleMode, ModeSpec, ToConsole, json::ToJson},
    server::RemoteInfo,
};

/// Supported output modes for `mcpm node info` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mcpm node info` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) node: &'a NodeInfo,
    pub(crate) full_command: bool,
    pub(crate) remote: Option<&'a RemoteInfo>,
}

/// Stable JSON wire specifications for `mcpm node info` (reused by top-level `mcpm info`).
pub(crate) mod json {
    use crate::output::{json::JsonOutput, node::shared as snapshot, shared::workspace};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm node info --json` and the Node branch of `mcpm info --json`.
        pub(crate) struct Info {
            domain: enum {
                "node" as Node,
            },
            #[serde(flatten)]
            node: snapshot::json::NodeSnapshot,
            remote: Option<workspace::json::Remote>,
        }
    }

    impl JsonOutput for Info {}
}

/// Projects a Velocity Node snapshot + optional Remote metadata into its canonical JSON wire spec.
pub(crate) fn to_json_spec(node: &NodeInfo, remote: Option<&RemoteInfo>) -> json::Info {
    json::Info {
        domain: json::info::Domain::Node,
        node: node.to_json(),
        remote: remote.map(ToJson::to_json),
    }
}

impl ToJson for Output<'_> {
    type Spec = json::Info;

    fn to_json(&self) -> Self::Spec {
        to_json_spec(self.node, self.remote)
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        snapshot::write_console(out, self.node, self.full_command, self.remote, mode)
    }
}
