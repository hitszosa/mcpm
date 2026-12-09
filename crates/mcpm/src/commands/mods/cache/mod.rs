//! CLI adapter for selecting and explicitly caching whole mod archives and metadata.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;
use kacco::operations::mods::loading::selection::SelectionInput;
use kacco_lib::local::cache::mods::ModsCacheSelection;
use kacco_rich::rich;

use crate::{
    cli::mirror::MirrorArgs,
    commands::{
        CommandOutcome,
        source_support::SourcesArgs,
        supports::mods::{
            cache::{
                self,
                args::WriteArgs,
                output::{DisplayArgs, Presentation},
            },
            loaders::LoaderArgs,
            selection::{self, ItemArgs},
        },
    },
    help::Help,
    output,
};

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Selection",
        &rich!(
            "Positional inputs match filename, exact modid, then exact display name in `-d`/`--directory`. Redirected stdin appends one item per nonblank line (`--input` controls interpretation). Use `-a`/`--all` to select every outer JAR; passing no targets exits with an error."
        ),
    )
    .section(
        "Caching Behavior",
        &rich!(
            "
            - Stores the full outer JAR even when a nested mod matches, deduplicated by BLAKE3. `--mode` defaults to `copy`; hard-link modes share write protection with the source.
            - `--metas`/`--meta` select `meta` and `ident` (default: both); `--no-metas` imports content only. `--sources`/`--source` select providers (default: both); explicit selections replace defaults.
            - `-f`/`--force` refreshes requested results even when cached entries exist. Completed writes are retained when later files fail, and any failure exits non-zero.
            - With `--ssh`, mod paths, cache directories, and provider requests run on the target host.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on TTY and non-TTY): per-stage progress on interactive TTYs and a summary (`--details` adds per-file records); plain uncolored text when redirected.
            - [JSON](primary) (`--json`): JSON object with `files` (full per-file records), `selection_errors`, and `summary`.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct CacheArgs {
    #[command(flatten)]
    items: ItemArgs,
    /// Source directory for relative filenames, modid/name lookup and --all.
    #[arg(short = 'd', long, value_name = "PATH", default_value = ".")]
    directory: PathBuf,
    #[command(flatten)]
    writing: WriteArgs,
    /// Target cache; explicit directories must already be initialized.
    #[arg(long, value_name = "PATH")]
    cache_dir: Option<PathBuf>,
    #[command(flatten)]
    sources: SourcesArgs,
    #[command(flatten)]
    mirror: MirrorArgs,
    #[command(flatten)]
    display: DisplayArgs,
    #[command(flatten)]
    loaders: LoaderArgs,
}

pub(super) fn run(args: CacheArgs, ssh: crate::ssh::SshArgs) -> Result<CommandOutcome> {
    let format = output::resolve("mods cache", output::mods::cache::MODE)?;
    let selected = args.items.read()?;
    selection::ensure_non_empty(&selected)?;
    let selection = SelectionInput::from_selection(selected)?;
    let mut scope = kacco::operations::mods::loading::ScopeInput::Directory {
        directory: args.directory,
        loaders: args.loaders.ids(),
        cache: Some(
            args.cache_dir
                .map(|path| ModsCacheSelection::Directory { path })
                .unwrap_or(ModsCacheSelection::Default),
        ),
    };
    let specifications = args.sources.selected()?;
    let mirror_overrides = args.mirror.mirror_overrides()?;
    crate::commands::execution::Runtime::new()?.block_on(async {
        let executor = crate::commands::supports::mods::target::executor(&mut scope, ssh).await?;
        let output = Presentation::new(args.display, format);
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
