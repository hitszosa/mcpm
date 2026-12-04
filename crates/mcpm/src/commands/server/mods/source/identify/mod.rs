//! Passes server-owned selections to the complete Host identification operation.

use anyhow::{Result, ensure};
use clap::Args;

use super::super::input::FileArgs;
use crate::{
    commands::{execution::Runtime, source_support::identify},
    ssh::SshArgs,
};
use mcpm_backend::operations::mods::loading::{ScopeInput, selection::SelectionInput};

#[derive(Args, Debug)]
#[command(
    after_help = format!("Modes: Console (field groups) and Raw (TSV; --raw or redirected stdout); Remote supported through --ssh.\n\nWith --ssh, server selection, file reads, cache reuse and source requests run on the selected host.\nInputs match filename, then exact modid, then exact mod name in the server's mods directory.\nPaths are relative to that directory; mods/ prefixes are accepted. Use -a/--all to select every mod.\nRedirected stdin appends one selection per line; --input sets its interpretation.\nWithout --source/--sources, configured default sources are queried concurrently and printed in source order. Matching uses file contents and is independent of Minecraft version or loader compatibility.\nUse -f/--force to bypass cached identification hits and query selected sources directly. --columns, --column and -C select fields; -H/--headers adds a Raw header.\nOptional Raw columns query_status, cache_coverage and origin describe Host query results.\n\nExamples:\n  {server} mods source identify -s ./my-server -a\n  {server} mods source identify create.jar --sources modrinth,curseforge -f\n  {server} mods source identify --modid create --source modrinth --columns path,source,project,id,status\n  printf '%s\\n' create | {server} mods source identify --input modid -H", server = crate::program::roots().server)
)]
pub(super) struct IdentifyArgs {
    #[command(flatten)]
    files: FileArgs,
    #[command(flatten)]
    options: identify::IdentifyOptions,
}

pub(super) fn run(args: IdentifyArgs, ssh: SshArgs) -> Result<()> {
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
        args.options,
        scope,
        SelectionInput::from_selection(selection)?,
        &executor,
    )
}
