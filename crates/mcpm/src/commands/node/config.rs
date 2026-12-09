//! Velocity Node configuration CLI adapter (`mcpm node config`) restricting targets to `node.toml` and `velocity.toml`.

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco::workspace::HostDomain;
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::config::{self as managed_config, NodeConfigTarget},
    },
    help::Help,
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let node = &crate::program::roots().node;
    let mut help = Help::new();
    help.section(
        "Targets",
        &rich!(
            "
            - `conf` (aliases `default`, `node`; used when `[CONF]` is omitted): `node.toml` in the Velocity Node workspace.
            - `velocity`: `velocity.toml` in the Velocity working directory.
            - Server-only targets (`launch`, `server`) are rejected by this command; omit `[COMMAND]` to run `show`.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - `show` (default): supports `console`, `tsv`, `json` (TTY default: `console`; redirected default: `tsv`, or `json`/`console` when configured in `frontend/cli.toml`). Pass `-H`/`--headers` and `--columns`/`--column` (`key`, `value_type`, `value`, `redacted`) for TSV.
            - `show --raw-file`: supports `console` and `json` only (`--tsv` exits with code `2`; both TTY and redirected default to plain `console`).
            - `get`, `set`, `unset`, `patch`, `validate`, `schema`, `path`: support `console` and `json` (TTY and redirected default: `console`; pass `--json` for structured output).
            - `tui` is not supported; passing `--tui` exits with code `2`.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            `{node} config -s ./proxy`

            `{node} config -s ./proxy velocity show --tsv -H`

            `{node} config -s ./proxy set port=25577`

            `{node} config -s ./proxy velocity set show-max-players=500 --create`

            `{node} config -s ./proxy validate --all`
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(defer(|cmd| managed_config::configure_command(
    cmd,
    crate::program::roots().node.command("config"),
    after_help(),
    Some("Target configuration file; defaults to `conf` (`node.toml`)."),
)))]
pub(super) struct NodeConfigArgs {
    #[command(flatten)]
    inner: managed_config::ConfigArgs<NodeConfigTarget>,
}

pub(super) fn run(args: NodeConfigArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    managed_config::run(args.inner, Some(HostDomain::Node), ssh)
}
