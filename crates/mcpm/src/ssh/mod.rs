//! Shared SSH target options; transport construction belongs to kaccod link.

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::Args;

mod connection;

#[derive(Args, Debug, Default)]
pub(crate) struct SshArgs {
    /// SSH connection command, e.g. "ssh -i key -p 2222 user@host".
    #[arg(
        long,
        global = true,
        value_name = "COMMAND",
        help = format!("SSH connection command, e.g. \"ssh -i key -p 2222 user@host\"; supported by {} new/init/add-loader/info/launch/attach/logs/exec/stop/kill/wait/status/stash/mods, {} <subcommand>, and {} cache/mods/debug lock. Source queries run on the selected Host.", crate::program::roots().server, crate::program::roots().node, crate::program::roots().tools),
        help_heading = "Global options"
    )]
    ssh: Option<String>,
    /// Remote kaccod executable path; requires --ssh. Windows SSH must use cmd as its default shell.
    #[arg(
        long,
        global = true,
        value_name = "PATH",
        help = "Remote kaccod daemon executable path; requires --ssh. Defaults to the remote daemon.path record, then PATH with a warning if the record is missing. Windows SSH requires cmd as its default shell and Windows PowerShell.",
        help_heading = "Global options"
    )]
    ssh_daemon: Option<String>,
}

impl SshArgs {
    pub(crate) fn is_requested(&self) -> bool {
        self.ssh.is_some() || self.ssh_daemon.is_some()
    }

    /// Best-effort display identity without revealing the full connection command.
    pub(crate) fn destination(&self) -> Option<String> {
        self.ssh.as_deref().and_then(connection::destination)
    }

    /// Explicit CLI options for a command shown on the invoking terminal.
    pub(crate) fn explicit_arguments(&self) -> impl Iterator<Item = (&'static str, &str)> {
        [
            ("--ssh", self.ssh.as_deref()),
            ("--ssh-daemon", self.ssh_daemon.as_deref()),
        ]
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?)))
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self.ssh_daemon.is_some() && self.ssh.is_none() {
            bail!("--ssh-daemon requires --ssh");
        }
        Ok(())
    }

    pub(crate) fn explicit_connection(&self) -> Result<Option<kacco_exec::service::Connection>> {
        self.validate()?;
        Ok(self.ssh.as_ref().map(|ssh| {
            kacco_exec::service::Connection::new(ssh.clone(), self.ssh_daemon.clone())
        }))
    }

    /// Explicit --ssh takes precedence. A missing path never triggers workspace discovery.
    pub(crate) async fn create_executor(
        &self,
        path: Option<PathBuf>,
    ) -> Result<(
        kacco_exec::service::Executor,
        Option<PathBuf>,
        Option<crate::server::RemoteInfo>,
    )> {
        use kacco_exec::service::{Executor, Target};
        let explicit = self.explicit_connection()?;
        let from_workspace = explicit.is_none() && path.is_some();
        let (target, path) = match path {
            Some(path) => {
                let (target, path) = kacco::workspace::resolve(path, explicit).await?;
                (target, Some(path))
            }
            None => (explicit.map(Target::Remote).unwrap_or(Target::Local), None),
        };
        let remote = match &target {
            Target::Local => None,
            Target::Remote(connection) if from_workspace => Some(crate::server::RemoteInfo {
                path: path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default(),
                ssh: connection.ssh.clone(),
                destination: connection::destination(&connection.ssh),
                executable: connection.daemon.clone().unwrap_or_else(|| "kaccod".into()),
            }),
            Target::Remote(_) => None,
        };
        let target = match target {
            Target::Local => {
                crate::config::ensure_local_backend_initialized()?;
                Target::Local
            }
            Target::Remote(connection) => Target::Remote(
                connection
                    .with_app_name("mcpm")
                    .with_user_agent(crate::config::default_user_agent()),
            ),
        };
        let executor = Executor::open_with_config(target, &crate::config::get().link).await?;
        crate::logging::subscribe_executor(&executor).await?;
        Ok((executor, path, remote))
    }
}
