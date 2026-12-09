//! Shared SSH target options; transport construction belongs to kaccod link.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::Args;

mod connection;

/// Full cluster resolution metadata produced when a CLI command addresses `@route[/subroute...]`.
#[derive(Debug, Clone)]
pub(crate) struct ClusterSelection {
    /// Canonical root Velocity Node workspace path where `@route...` resolution began.
    pub(crate) root: PathBuf,
    /// Remote display identity anchored at `root` when connected through a registered Remote root.
    pub(crate) root_remote: Option<crate::server::RemoteInfo>,
    /// Canonical matched route segments from `root` to the resolved child target.
    pub(crate) route_path: Vec<String>,
    /// Direct parent Velocity Node and route key required by cluster-aware `shim::Launch`.
    pub(crate) direct_child: kacco::operations::cluster::ClusterChildRef,
    /// Validated domain (`Server` or `Node`) of the resolved target child.
    pub(crate) target_domain: kacco::workspace::HostDomain,
}

/// Connected Host executor and resolved workspace target (with optional cluster selection metadata
/// when addressed through `@route[/subroute...]`).
pub(crate) struct ResolvedWorkspace {
    pub(crate) executor: kacco_exec::service::Executor,
    pub(crate) path: PathBuf,
    pub(crate) remote: Option<crate::server::RemoteInfo>,
    pub(crate) cluster_selection: Option<ClusterSelection>,
}

#[derive(Args, Debug, Default)]
pub(crate) struct SshArgs {
    /// SSH connection command, e.g. "ssh -i key -p 2222 user@host".
    #[arg(
        long,
        global = true,
        value_name = "COMMAND",
        help = format!("SSH connection command, e.g. \"ssh -i key -p 2222 user@host\"; supported by {} new/init/add-loader/config/info/launch/attach/logs/exec/stop/kill/wait/status/reload/stash/mods, {} <subcommand>, and {} cache/mods/debug lock. Source queries run on the selected Host.", crate::program::roots().server, crate::program::roots().node, crate::program::roots().tools),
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

    /// Connects to the Host owning `path`, resolving `@route[/subroute...]` cluster child selectors
    /// against the current workspace root (`.` on the local or Remote/SSH host).
    pub(crate) async fn connect_workspace(&self, path: PathBuf) -> Result<ResolvedWorkspace> {
        if let Some(selector) = kacco::operations::cluster::parse_child_selector(&path)? {
            let (executor, root, mut root_remote) =
                self.create_executor(Some(PathBuf::from("."))).await?;
            let root = root.unwrap_or_else(|| PathBuf::from("."));
            let resolved = executor
                .call::<kacco::operations::cluster::ResolveChild>(
                    kacco::operations::cluster::ResolveChildInput {
                        root,
                        raw: selector.raw,
                        segments: selector.segments,
                    },
                )
                .await?;
            if let Some(info) = &mut root_remote {
                info.path = resolved.root.display().to_string();
            }
            let mut remote = root_remote.clone();
            if let Some(info) = &mut remote {
                info.path = resolved.target.display().to_string();
            }
            let direct_child = resolved.child_ref();
            let cluster_selection = ClusterSelection {
                root: resolved.root,
                root_remote,
                route_path: resolved.route_path,
                direct_child,
                target_domain: resolved.domain,
            };
            return Ok(ResolvedWorkspace {
                executor,
                path: resolved.target,
                remote,
                cluster_selection: Some(cluster_selection),
            });
        }

        let (executor, resolved, remote) = self.create_executor(Some(path)).await?;
        let path = resolved.context("workspace command requires a target directory path")?;
        Ok(ResolvedWorkspace {
            executor,
            path,
            remote,
            cluster_selection: None,
        })
    }
}
