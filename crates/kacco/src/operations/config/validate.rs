//! Read-only configuration validation Host operation (`config.validate`) supporting single-target
//! and workspace-wide (`--all`) validation aligned with Host `RestartDefaultsConfig`.

use std::path::Path;

use anyhow::{Context, Result};
use kacco_exec::operation::Operation;
use kacco_lib::local::{
    managed::{journal::WorkspaceLock, process::RestartDefaultsConfig},
    mc::server::{config as server_config, properties},
    node::{config as node_config, velocity_toml},
};

use crate::workspace;

use super::{ConfigTarget, ResolvedConfigTarget, ValidateInput, ValidateOutput, ValidatedFile};

/// Validates one configuration file or all configuration files in a workspace (`config.validate`).
pub struct Validate;

impl Operation for Validate {
    const ID: &'static str = "config.validate";
    type Input = ValidateInput;
    type Output = ValidateOutput;

    async fn run(input: Self::Input) -> Result<Self::Output> {
        let restart_defaults = crate::config::current().server.restart.clone();
        tokio::task::spawn_blocking(move || {
            let root =
                std::fs::canonicalize(&input.server).context("failed to resolve workspace root")?;
            let domain = workspace::resolve_host_domain(&root, input.expected_domain)?;
            workspace::require_current_for_domain(&root, domain)?;

            let targets: Vec<ResolvedConfigTarget> = if input.all {
                ResolvedConfigTarget::all_for_domain(domain)
            } else {
                let target = input.target.unwrap_or(ConfigTarget::Conf);
                vec![ResolvedConfigTarget::resolve(domain, target)?]
            };

            let lock = WorkspaceLock::acquire_read(&root)?;
            let mut files = Vec::with_capacity(targets.len());
            for resolved in targets {
                let missing_is_ok = input.all && resolved.is_optional_external();
                files.push(validate_one(
                    &root,
                    &lock,
                    resolved,
                    missing_is_ok,
                    &restart_defaults,
                )?);
            }

            let valid = files.iter().all(|file| file.valid);
            Ok(ValidateOutput {
                domain,
                valid,
                files,
            })
        })
        .await
        .context("config.validate task panicked")?
    }
}

fn validate_one(
    root: &Path,
    lock: &WorkspaceLock,
    resolved: ResolvedConfigTarget,
    missing_is_ok: bool,
    restart_defaults: &RestartDefaultsConfig,
) -> Result<ValidatedFile> {
    let (file, outcome) = match resolved {
        ResolvedConfigTarget::ServerConf => {
            let (path, outcome) =
                server_config::edit::validate_conf_locked(root, lock, restart_defaults)?;
            (Some(path), outcome)
        }
        ResolvedConfigTarget::ServerLaunch => {
            let (path, outcome) =
                server_config::edit::validate_launch_locked(root, lock, restart_defaults)?;
            (Some(path), outcome)
        }
        ResolvedConfigTarget::ServerProperties => {
            properties::validate_properties_locked(root, lock, missing_is_ok)?
        }
        ResolvedConfigTarget::NodeConf => {
            let (path, outcome) =
                node_config::edit::validate_node_locked(root, lock, restart_defaults)?;
            (Some(path), outcome)
        }
        ResolvedConfigTarget::NodeVelocity => {
            velocity_toml::edit::validate_velocity_locked(root, lock, missing_is_ok)?
        }
    };

    Ok(ValidatedFile {
        target: resolved.target(),
        filename: resolved.filename().to_owned(),
        file,
        exists: outcome.exists,
        valid: outcome.valid,
        errors: outcome.errors,
    })
}
