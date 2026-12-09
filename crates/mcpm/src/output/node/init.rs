//! Output contract and stderr publication notices for `mcpm node init` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco::operations::node::init::{Initialized, Publication};
use kacco_rich::rich;

use super::shared as snapshot;
use crate::{
    display::{
        console::ConsoleWriter,
        rich::{block, tip},
        style::{OutputStyle, text},
    },
    output::{ConsoleMode, ModeSpec, ToConsole, json::ToJson},
    server::RemoteInfo,
};

/// Supported output modes for `mcpm node init` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mcpm node init` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) initialized: &'a Initialized,
    pub(crate) full_command: bool,
    pub(crate) remote: Option<&'a RemoteInfo>,
}

/// Stable JSON wire specifications for `mcpm node init`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, node::shared as snapshot, shared::workspace};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm node init --json`.
        pub(crate) struct Init {
            node: snapshot::json::NodeSnapshot,
            git: Option<workspace::json::Git>,
            publication: Option<{
                created: [String],
                replaced: [String],
                preserved: [String],
                removed: [String],
                entry_configured: bool,
            }>,
            remote: Option<workspace::json::Remote>,
        }
    }

    impl JsonOutput for Init {}
}

impl ToJson for Output<'_> {
    type Spec = json::Init;

    fn to_json(&self) -> Self::Spec {
        let publication = self
            .initialized
            .publication
            .as_ref()
            .map(|pub_| json::init::Publication {
                created: pub_
                    .created
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
                replaced: pub_
                    .replaced
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
                preserved: pub_
                    .preserved
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
                removed: pub_
                    .removed
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
                entry_configured: pub_.entry_configured,
            });

        json::Init {
            node: self.initialized.node.to_json(),
            git: self.initialized.git.as_ref().map(ToJson::to_json),
            publication,
            remote: self.remote.map(ToJson::to_json),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        if let Some(git) = &self.initialized.git {
            git.to_console(out, mode)?;
        }
        snapshot::write_console(
            out,
            &self.initialized.node,
            self.full_command,
            self.remote,
            mode,
        )?;
        let node_toml_missing = !self.initialized.node.configuration.node_toml;
        let mut output = ConsoleWriter::new(out);
        if mode == ConsoleMode::Plain {
            writeln!(output, "Status: initialized")?;
            if node_toml_missing {
                writeln!(output, "Node config: missing")?;
            }
            return Ok(());
        }
        let style = OutputStyle::new();
        writeln!(output)?;
        block(
            &mut output,
            &rich!("[Initialized successfully.](success)"),
            &style,
        )?;
        if node_toml_missing {
            let init_cmd = crate::program::roots().node.command("init");
            let launch_cmd = crate::program::roots().node.command("launch");
            tip(
                &mut output,
                &rich!(
                    "`node.toml` is missing. Before running `{launch_cmd}`, configure an entry by rerunning `{init_cmd} --force` with the node identity and `--entry jar@velocity.jar`."
                ),
                &style,
            )?;
        }
        Ok(())
    }
}

/// Renders `node init` filesystem publication notices on stderr in Console mode.
pub(crate) fn write_publication(
    output: &mut impl Write,
    publication: &Publication,
) -> io::Result<()> {
    let style = OutputStyle::stderr();
    let mut output = ConsoleWriter::new(output);
    for (action, paths) in [
        ("Created", &publication.created),
        ("Replaced", &publication.replaced),
        ("Preserved", &publication.preserved),
        ("Removed", &publication.removed),
    ] {
        for path in paths {
            writeln!(
                output,
                "{} {}",
                style.muted(action),
                style.muted(text(&path.display().to_string()))
            )?;
        }
    }
    Ok(())
}
