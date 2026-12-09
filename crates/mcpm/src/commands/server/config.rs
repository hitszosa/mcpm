//! Auto-routed top-level configuration CLI adapter (`mcpm config`) supporting both Server and Node workspaces.

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::config::{self as managed_config, AutoConfigTarget},
    },
    help::Help,
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let server = &crate::program::roots().server;
    let node = &crate::program::roots().node;
    let mut help = Help::new();
    help.section(
        "Targets",
        &rich!(
            "
            - `conf` (alias `default`, used when `[CONF]` is omitted): `conf.toml` on a Minecraft Server workspace, or `node.toml` on a Velocity Node workspace.
            - `launch`: `launch.toml` (Minecraft Server only).
            - `server` (alias `properties`): `server.properties` in the server working directory (Minecraft Server only).
            - `velocity`: `velocity.toml` in the node working directory (Velocity Node only).
            - Omit `[COMMAND]` to run `show` on the selected target; use `{node} config --help` for Velocity-only targets.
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
            `{server} config`

            `{server} config --tsv -H --columns key,value`

            `{server} config server get online-mode motd`

            `{server} config set port=25566 jvm.heap.maximum=4G`

            `{server} config patch '{{\"server\":{{\"port\":25570}}}}'`

            `{server} config validate --all`
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(defer(|cmd| managed_config::configure_command(
    cmd,
    crate::program::roots().server.command("config"),
    after_help(),
    None,
)))]
pub(super) struct ServerConfigArgs {
    #[command(flatten)]
    inner: managed_config::ConfigArgs<AutoConfigTarget>,
}

pub(super) fn run(args: ServerConfigArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    managed_config::run(args.inner, None, ssh)
}
