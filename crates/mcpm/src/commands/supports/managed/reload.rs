//! Shared Velocity node and cluster single-layer reload execution flow.

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result};
use kacco::{
    operations::node::reload::{Reload, ReloadInput},
    workspace::HostDomain,
};
use kacco_exec::error::TippedError;
use kacco_rich::rich;

use super::shim_support;
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    output::{self, OutputFormat, shared::managed::reload as reload_contract},
    ssh::SshArgs,
};

/// Parameters for executing `node.reload` on a target Host workspace.
pub(crate) struct ReloadRequest {
    pub(crate) server: PathBuf,
    pub(crate) expected_domain: Option<HostDomain>,
    pub(crate) no_start: bool,
    pub(crate) format: OutputFormat,
}

/// Runs single-layer Velocity node/cluster reload, prints non-fatal issues to stderr in Console
/// mode, and writes stdout summary in Console or JSON format.
pub(crate) fn run(request: ReloadRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = request.format;
    let runtime = Runtime::new()?;
    let (result, remote) = runtime.block_on(async {
        let (executor, server, remote) = shim_support::connect(ssh, request.server).await?;
        let output = executor
            .call::<Reload>(ReloadInput {
                server,
                expected_domain: request.expected_domain,
                no_start: request.no_start,
            })
            .await
            .map_err(|error| attach_top_level_domain_tip(error, request.expected_domain))?;
        Ok::<_, anyhow::Error>((output, remote))
    })?;

    if format == OutputFormat::Console {
        crate::output::shared::managed::cluster::write_issues(&result.issues);
    }

    let out = reload_contract::Output {
        result: &result,
        remote: remote.as_ref(),
    };
    let mut stdout = io::stdout().lock();
    output::render_console_json(&mut stdout, &out, format)
        .context("failed to write reload output")?;
    stdout.flush().context("failed to flush reload output")?;
    Ok(CommandOutcome::Completed)
}

fn attach_top_level_domain_tip(
    error: anyhow::Error,
    expected_domain: Option<HostDomain>,
) -> anyhow::Error {
    if expected_domain.is_some() {
        return error;
    }
    let rendered = format!("{error:#}");
    if !rendered.contains(
        "is a Minecraft Server workspace; this operation requires a Velocity Node workspace",
    ) {
        return error;
    }
    let server_root = match crate::program::try_roots() {
        Some(roots) => roots.server.to_string(),
        None => "mcpm".to_owned(),
    };
    let tip = rich!(
        "`reload` is only supported for Velocity Node workspaces (`node.toml`). For a Minecraft Server, run server commands via `{server_root} exec` or restart it with `{server_root} stop` and `{server_root} launch`."
    );
    TippedError::new(error, Some(tip.clone()), Some(tip)).into()
}
