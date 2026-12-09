//! Atomic configuration mutation Host operation (`config.mutate`) unifying `set`, `unset`, and
//! RFC 7396 `patch` across all 5 managed and external workspace config files.

use anyhow::{Context, Result, ensure};
use kacco_exec::operation::Operation;
use kacco_lib::local::{
    mc::server::{config as server_config, properties},
    node::{config as node_config, velocity_toml},
};

use super::{MutateInput, MutateOutput, ResolvedConfigTarget, resolve_workspace_target};

/// Atomically applies ordered `Set` / `Unset` / `Patch` mutations to a configuration file
/// (`config.mutate`).
pub struct Mutate;

impl Operation for Mutate {
    const ID: &'static str = "config.mutate";
    type Input = MutateInput;
    type Output = MutateOutput;

    async fn run(input: Self::Input) -> Result<Self::Output> {
        let restart_defaults = crate::config::current().server.restart.clone();
        tokio::task::spawn_blocking(move || {
            let (root, resolved) =
                resolve_workspace_target(&input.server, input.expected_domain, input.target)?;
            ensure!(
                !input.mutations.is_empty(),
                "at least one mutation is required"
            );

            let result = match resolved {
                ResolvedConfigTarget::ServerConf => server_config::edit::mutate_conf(
                    &root,
                    &input.mutations,
                    input.dry_run,
                    &restart_defaults,
                )?,
                ResolvedConfigTarget::ServerLaunch => server_config::edit::mutate_launch(
                    &root,
                    &input.mutations,
                    input.dry_run,
                    &restart_defaults,
                )?,
                ResolvedConfigTarget::ServerProperties => {
                    let prop_mutations = properties::bind_mutations(&input.mutations)?;
                    properties::mutate_properties(
                        &root,
                        &prop_mutations,
                        input.create,
                        input.dry_run,
                        input.show_secrets,
                    )?
                }
                ResolvedConfigTarget::NodeConf => node_config::edit::mutate_node(
                    &root,
                    &input.mutations,
                    input.dry_run,
                    &restart_defaults,
                )?,
                ResolvedConfigTarget::NodeVelocity => velocity_toml::edit::mutate_velocity(
                    &root,
                    &input.mutations,
                    input.create,
                    input.force,
                    input.dry_run,
                    &restart_defaults,
                )?,
            };

            let running = crate::shim::is_running_best_effort(&root);

            Ok(MutateOutput {
                domain: resolved.domain(),
                target: resolved.target(),
                file: result.file,
                filename: resolved.filename().to_owned(),
                created: result.created,
                changed: result.changed,
                dry_run: input.dry_run,
                running,
                changes: result.changes,
                warnings: result.warnings,
            })
        })
        .await
        .context("config.mutate task panicked")?
    }
}
