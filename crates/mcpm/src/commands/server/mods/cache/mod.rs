//! Server-scoped explicit mod caching; the file-owning host resolves selection and storage.

use super::input::FileArgs;
use crate::{
    cli::mirror::MirrorArgs,
    commands::source_support::SourcesArgs,
    commands::supports::mods::{
        cache::{
            self,
            args::WriteArgs,
            output::{DisplayArgs, Presentation},
        },
        selection,
    },
    help::Help,
    ssh::SshArgs,
};
use anyhow::Result;
use clap::Args;
use mcpm_rich::rich;

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Selection",
        &rich!(
            "Positional inputs match filename, exact modid, then exact display name in the server's `mods/` directory (`mods/` prefixes are accepted). Redirected stdin appends one item per nonblank line (`--input` controls interpretation). Use `-a`/`--all` to select every outer JAR; passing no targets exits with an error."
        ),
    )
    .section(
        "Caching Behavior",
        &rich!(
            "
            - Identifies metadata using only the server's declared loader and stores the full outer JAR, deduplicated by BLAKE3.
            - `--metas`/`--meta` select `meta` and `ident` (default: both); `--no-metas` imports content only. `--sources`/`--source` select providers (default: both); explicit selections replace defaults.
            - `-f`/`--force` refreshes requested results. Completed writes are retained when later files fail, and any failure exits non-zero.
            - With `--ssh` or a registered Remote workspace, file access, cache storage, provider requests, and API keys run on the target host.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): per-stage progress and a summary; `--details` adds per-file records.
            - [Raw](primary) (`--raw` or redirected stdout): NDJSON, one JSON object per selected file.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct CacheArgs {
    #[command(flatten)]
    files: FileArgs,
    #[command(flatten)]
    writing: WriteArgs,
    #[command(flatten)]
    sources: SourcesArgs,
    #[command(flatten)]
    mirror: MirrorArgs,
    #[command(flatten)]
    display: DisplayArgs,
}

pub(super) fn run(args: CacheArgs, ssh: SshArgs) -> Result<()> {
    let (path, selected) = args.files.read()?;
    selection::ensure_non_empty(&selected)?;
    let specifications = args.sources.selected()?;
    let mirror_overrides = args.mirror.mirror_overrides()?;
    crate::commands::execution::Runtime::new()?.block_on(async {
        let mut scope = mcpm_backend::operations::mods::loading::ScopeInput::Server {
            path,
            no_cache: false,
        };
        let executor = crate::commands::supports::mods::target::executor(&mut scope, ssh).await?;
        let selection =
            mcpm_backend::operations::mods::loading::selection::SelectionInput::from_selection(
                selected,
            )?;
        let output = Presentation::new(args.display);
        cache::run(
            &executor,
            scope,
            selection,
            args.writing,
            &specifications,
            mirror_overrides,
            output,
        )
        .await
    })
}
