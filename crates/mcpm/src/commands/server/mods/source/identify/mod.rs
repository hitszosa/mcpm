//! Passes server-owned selections to the complete Host identification operation.

use anyhow::{Result, ensure};
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

use super::super::input::FileArgs;
use crate::{
    commands::{CommandOutcome, execution::Runtime, source_support::identify},
    help::Help,
    ssh::SshArgs,
};
use kacco::operations::mods::loading::{ScopeInput, selection::SelectionInput};

fn after_help() -> StyledStr {
    let server = &crate::program::roots().server;
    let mut help = Help::new();
    help.section(
        "Selection & Sources",
        &rich!(
            "
            - Inputs match filename, then exact modid, then exact display name in the server's `mods/` directory (`mods/` prefixes are accepted). Use `-a`/`--all` to select every mod; redirected stdin appends one selection per line (`--input` controls interpretation).
            - Without `--source`/`--sources`, configured default sources are queried concurrently and printed in source order. Matching uses file contents regardless of Minecraft version or loader compatibility.
            - With `--ssh` or a registered Remote workspace, server selection, file reads, cache reuse, and source requests run on the target host.
            "
        ),
    )
    .section(
        "Cache Reuse",
        &rich!(
            "
            - The configured cache is read-only: hits skip source requests, and misses never write.
            - `-f`/`--force` bypasses cached hits and queries selected sources directly; `--no-cache` disables cache lookup.
            "
        ),
    )
    .section(
        "Examples",
        &rich!(
            "
            - `{server} mods source identify -s ./my-server -a`
            - `{server} mods source identify create.jar --sources modrinth,curseforge -f`
            - `{server} mods source identify --modid create --source modrinth --columns path,source,project,id,status`
            - `printf '%s\\n' create | {server} mods source identify --input modid --tsv -H`
            - `{server} mods source identify -a --json`
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): grouped fields; `-C`/`--columns`/`--column` filter fields.
            - [TSV](primary) (`--tsv` or redirected stdout): tab-separated rows; `-H`/`--headers` prints column names, `-C`/`--columns`/`--column` select columns, and optional columns `query_status`, `cache_coverage`, and `origin` report lookup details.
            - [JSON](primary) (`--json`): JSON object containing `summary`, `diagnostics`, and per-file `items` with nested `sources` matches and hashes.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct IdentifyArgs {
    #[command(flatten)]
    files: FileArgs,
    #[command(flatten)]
    options: identify::IdentifyOptions,
}

pub(super) fn run(args: IdentifyArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = identify::resolve_format()?;
    let (server, selection) = args.files.read()?;
    ensure!(
        !selection.is_empty(),
        "provide mod selections as arguments, via stdin, or pass -a/--all"
    );
    args.options.validate_sources()?;
    let runtime = Runtime::new()?;
    let mut scope = ScopeInput::Server {
        path: server,
        no_cache: args.options.cache.no_cache,
    };
    let executor = runtime.block_on(crate::commands::supports::mods::target::executor(
        &mut scope, ssh,
    ))?;
    identify::run_selection_at(
        format,
        args.options,
        scope,
        SelectionInput::from_selection(selection)?,
        &executor,
    )
}
