//! Read-only Host configuration operations: `config.show`, `config.get`, and `config.path`.

use anyhow::{Context, Result};
use kacco_exec::operation::Operation;
use kacco_lib::local::{
    mc::server::{config as server_config, properties},
    node::{config as node_config, velocity_toml},
};

use super::{
    GetInput, GetOutput, PathInput, PathOutput, ResolvedConfigTarget, ShowInput, ShowOutput,
    resolve_workspace_target,
};

/// Reads and projects an entire configuration file (`config.show`).
pub struct Show;

impl Operation for Show {
    const ID: &'static str = "config.show";
    type Input = ShowInput;
    type Output = ShowOutput;

    async fn run(input: Self::Input) -> Result<Self::Output> {
        tokio::task::spawn_blocking(move || {
            let (root, resolved) =
                resolve_workspace_target(&input.server, input.expected_domain, input.target)?;
            let (file, doc) = match resolved {
                ResolvedConfigTarget::ServerConf => {
                    server_config::edit::show_conf(&root, input.raw_file)?
                }
                ResolvedConfigTarget::ServerLaunch => {
                    server_config::edit::show_launch(&root, input.raw_file)?
                }
                ResolvedConfigTarget::ServerProperties => {
                    properties::show_properties(&root, input.raw_file, input.show_secrets)?
                }
                ResolvedConfigTarget::NodeConf => {
                    node_config::edit::show_node(&root, input.raw_file)?
                }
                ResolvedConfigTarget::NodeVelocity => {
                    velocity_toml::edit::show_velocity(&root, input.raw_file)?
                }
            };

            Ok(ShowOutput {
                domain: resolved.domain(),
                target: resolved.target(),
                file,
                filename: resolved.filename().to_owned(),
                data: doc.data,
                sections: doc.sections,
                entries: doc.entries,
                raw: doc.raw,
                secrets_redacted: doc.secrets_redacted,
            })
        })
        .await
        .context("config.show task panicked")?
    }
}

/// Queries one or more keys from a configuration file (`config.get`).
pub struct Get;

impl Operation for Get {
    const ID: &'static str = "config.get";
    type Input = GetInput;
    type Output = GetOutput;

    async fn run(input: Self::Input) -> Result<Self::Output> {
        tokio::task::spawn_blocking(move || {
            let (root, resolved) =
                resolve_workspace_target(&input.server, input.expected_domain, input.target)?;
            let default = input.default.as_deref();
            let (file, entries) = match resolved {
                ResolvedConfigTarget::ServerConf => {
                    server_config::edit::get_conf(&root, &input.keys, default)?
                }
                ResolvedConfigTarget::ServerLaunch => {
                    server_config::edit::get_launch(&root, &input.keys, default)?
                }
                ResolvedConfigTarget::ServerProperties => {
                    properties::get_properties(&root, &input.keys, default)?
                }
                ResolvedConfigTarget::NodeConf => {
                    node_config::edit::get_node(&root, &input.keys, default)?
                }
                ResolvedConfigTarget::NodeVelocity => {
                    velocity_toml::edit::get_velocity(&root, &input.keys, default)?
                }
            };

            Ok(GetOutput {
                domain: resolved.domain(),
                target: resolved.target(),
                file,
                entries,
            })
        })
        .await
        .context("config.get task panicked")?
    }
}

/// Resolves the physical path and existence of a workspace configuration file (`config.path`).
pub struct Path;

impl Operation for Path {
    const ID: &'static str = "config.path";
    type Input = PathInput;
    type Output = PathOutput;

    async fn run(input: Self::Input) -> Result<Self::Output> {
        tokio::task::spawn_blocking(move || {
            let (root, resolved) =
                resolve_workspace_target(&input.server, input.expected_domain, input.target)?;
            let (file, exists) = resolved.inspect_path(&root)?;

            Ok(PathOutput {
                domain: resolved.domain(),
                target: resolved.target(),
                file,
                exists,
            })
        })
        .await
        .context("config.path task panicked")?
    }
}
