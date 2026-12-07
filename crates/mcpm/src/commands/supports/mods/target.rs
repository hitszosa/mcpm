//! Resolve a Mod flow's execution target without interpreting ordinary Mod paths as workspaces.

use crate::ssh::SshArgs;
use anyhow::Result;
use kacco::operations::mods::loading::ScopeInput;
use kacco_exec::service::Executor;

pub(in crate::commands) async fn executor(
    scope: &mut ScopeInput,
    ssh: SshArgs,
) -> Result<Executor> {
    match scope {
        ScopeInput::Server { path, .. } => {
            let resolved = ssh.connect_workspace(std::mem::take(path)).await?;
            *path = resolved.path;
            Ok(resolved.executor)
        }
        ScopeInput::Directory { .. } => {
            let (executor, _, _) = ssh.create_executor(None).await?;
            Ok(executor)
        }
    }
}
