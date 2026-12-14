//! Output contract and Console-mode stderr notices for `mcpm new` (`Console` and `JSON`).

use std::io::{self, Write};

use anyhow::Result;
use kacco::operations::server::{
    loader::LoaderRequest,
    new::{Installed, RconStatus},
};
use kacco_exec::error::PortableError;
use kacco_rich::rich;

use super::shared::snapshot;
use crate::{
    display::{
        console::ConsoleWriter,
        rich::{block, line},
        style::OutputStyle,
    },
    output::{ConsoleMode, ModeSpec, ToConsole, json::ToJson, shared::error},
    server::RemoteInfo,
};

/// Supported output modes for `mcpm new` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mcpm new` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) installed: &'a Installed,
    pub(crate) full_command: bool,
    pub(crate) eula_accepted: bool,
    pub(crate) notices: &'a [String],
    pub(crate) loader_error: Option<&'a error::json::Error>,
    pub(crate) remote: Option<&'a RemoteInfo>,
}

/// Stable JSON wire specifications for `mcpm new`.
pub(crate) mod json {
    use crate::output::{
        json::JsonOutput,
        server::shared::snapshot,
        shared::{error, workspace},
    };

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm new --json`.
        pub(crate) struct New {
            server: snapshot::json::ServerSnapshot,
            git: Option<workspace::json::Git>,
            java_major: Option<u32>,
            eula_accepted: bool,
            rcon: {
                status: #[serde(rename_all = "snake_case")] enum {
                    Created,
                    Disabled,
                    UnsupportedVersion,
                },
                port: Option<u16>,
                password: Option<String>,
            },
            notices: [String],
            loader_error: Option<error::json::Error>,
            remote: Option<workspace::json::Remote>,
        }
    }

    impl JsonOutput for New {}
}

impl ToJson for Output<'_> {
    type Spec = json::New;

    fn to_json(&self) -> Self::Spec {
        use json::new::{Rcon, rcon::Status};

        let rcon = match &self.installed.rcon {
            RconStatus::Created { port, password } => Rcon {
                status: Status::Created,
                port: Some(*port),
                password: Some(password.clone()),
            },
            RconStatus::UnsupportedVersion => Rcon {
                status: Status::UnsupportedVersion,
                port: None,
                password: None,
            },
            RconStatus::Disabled => Rcon {
                status: Status::Disabled,
                port: None,
                password: None,
            },
        };

        json::New {
            server: self.installed.server.to_json(),
            git: self.installed.git.as_ref().map(ToJson::to_json),
            java_major: self.installed.java_major,
            eula_accepted: self.eula_accepted,
            rcon,
            notices: self.notices.to_vec(),
            loader_error: self.loader_error.cloned(),
            remote: self.remote.map(ToJson::to_json),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        if let Some(git) = &self.installed.git {
            git.to_console(out, mode)?;
        }
        snapshot::write_console(
            out,
            &self.installed.server,
            self.full_command,
            self.remote,
            mode,
        )?;
        let mut output = ConsoleWriter::new(out);
        if mode == ConsoleMode::Plain {
            return writeln!(
                output,
                "Status: {}",
                if self.loader_error.is_some() {
                    "created_vanilla_loader_failed"
                } else {
                    "created"
                }
            );
        }
        writeln!(output)?;
        if self.loader_error.is_some() {
            block(
                &mut output,
                &rich!("[Vanilla server created, but mod loader installation failed.](warning)"),
                &OutputStyle::new(),
            )
        } else {
            block(
                &mut output,
                &rich!("[Server created successfully.](success)"),
                &OutputStyle::new(),
            )
        }
    }
}

/// Formats the canonical `add-loader` retry command for a failed mod-loader install request.
pub(crate) fn retry_add_loader_command(loader: &LoaderRequest) -> String {
    let target = match &loader.version {
        Some(version) => format!("{}:{version}", loader.family),
        None => loader.family.to_string(),
    };
    crate::program::roots()
        .server
        .command(&format!("add-loader {target}"))
}

/// Writes RCON credentials, EULA consent reminder, and partial loader-failure diagnostics to stderr
/// in Console mode (never called in JSON mode).
pub(crate) fn write_stderr_notices(
    info: &Installed,
    accepted: bool,
    loader_error: Option<&PortableError>,
    requested_loader: Option<&LoaderRequest>,
) -> Result<()> {
    {
        let mut stderr = io::stderr().lock();
        let mut output = ConsoleWriter::new(&mut stderr);
        let style = OutputStyle::stderr();
        match &info.rcon {
            RconStatus::Created { port, password } => {
                block(
                    &mut output,
                    &rich!("[Successfully configured RCON.](success)"),
                    &style,
                )?;
                writeln!(
                    output,
                    "{}",
                    line(&rich!("RCON port: [{port}](secondary)"), &style)
                )?;
                writeln!(
                    output,
                    "{}",
                    line(&rich!("RCON password: [{password}](secondary)"), &style)
                )?;
            }
            RconStatus::UnsupportedVersion => {
                let version = &info.server.minecraft_version;
                block(
                    &mut output,
                    &rich!(
                        "[Minecraft {version} was released before 1.9-pre4; RCON server.properties was not generated.](muted)"
                    ),
                    &style,
                )?;
            }
            RconStatus::Disabled => {}
        }
    }
    if !accepted {
        let url = kacco_lib::download::eula::EULA_URL;
        block(
            &mut ConsoleWriter::new(&mut io::stderr().lock()),
            &rich!(
                "[Minecraft EULA has not been accepted.](warning) Review `{url}` and edit the server's `eula.txt` before launching."
            ),
            &OutputStyle::stderr(),
        )?;
    }
    if let Some(error) = loader_error {
        crate::diagnostics::error(error.as_inner());
        if let Some(loader) = requested_loader {
            let retry = retry_add_loader_command(loader);
            block(
                &mut ConsoleWriter::new(&mut io::stderr().lock()),
                &rich!(
                    "The Vanilla server is intact. Retry loader installation with `{retry}`."
                ),
                &OutputStyle::stderr(),
            )?;
        }
    }
    Ok(())
}
