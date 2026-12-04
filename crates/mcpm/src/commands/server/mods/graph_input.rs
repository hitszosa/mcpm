//! Server graph request parameters and workspace-aware Executor selection.

use crate::ssh::SshArgs;
use anyhow::Result;
use clap::Args;
use mcpm_backend::operations::mods::loading::ScopeInput;
use mcpm_exec::service::Executor;
use std::path::PathBuf;

#[derive(Args, Debug)]
pub(super) struct ServerArgs {
    /// Registered server directory; defaults to the current directory.
    #[arg(short = 's', long = "server", value_name = "PATH", default_value = ".")]
    path: PathBuf,
}
impl ServerArgs {
    pub(super) async fn resolve(
        self,
        no_cache: bool,
        ssh: SshArgs,
    ) -> Result<(Executor, ScopeInput)> {
        resolve_server_scope(self.path, no_cache, ssh).await
    }
}

pub(super) async fn resolve_server_scope(
    path: PathBuf,
    no_cache: bool,
    ssh: SshArgs,
) -> Result<(Executor, ScopeInput)> {
    let mut scope = ScopeInput::Server { path, no_cache };
    let executor = crate::commands::supports::mods::target::executor(&mut scope, ssh).await?;
    Ok((executor, scope))
}
