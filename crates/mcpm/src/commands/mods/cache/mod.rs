//! CLI adapter for selecting and explicitly caching whole mod archives and metadata.

use mcpm_lib::local::cache::mods::ModsCacheSelection;
use std::path::PathBuf;

use anyhow::Result;
use clap::Args;

use crate::commands::source_support::SourcesArgs;
use crate::commands::supports::mods::{
    cache::{
        self,
        args::WriteArgs,
        output::{DisplayArgs, Presentation},
    },
    loaders::LoaderArgs,
    selection::{self, ItemArgs},
};
use crate::help::Help;
use mcpm_backend::operations::mods::loading::selection::SelectionInput;
use mcpm_rich::rich;

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "- [Console](important) (default in a terminal): shows per-stage progress and a summary; [--details](important) adds per-file records.\n- [Raw](important) ([--raw](important) or redirected stdout): writes one JSON object per selected file."
        ),
    )
    .section(
        "Selection",
        &rich!(
            "Positional inputs match a filename, then exact modid, then exact display name. Redirected stdin appends one item per nonblank line; [--input](important) controls stdin interpretation. Use [-a/--all](important) to select every outer JAR in [-d/--directory](important). Passing no targets exits with an error."
        ),
    )
    .section(
        "Caching Behavior",
        &rich!(
            "- Stores the full outer JAR even when a nested mod matches, deduplicated by BLAKE3. The default mode copies; hard-link modes share write protection with the source.\n- [--metas](important) / [--meta](important) select [meta](important) and [ident](important) (default both); [--no-metas](important) imports content only. [--sources](important) / [--source](important) select providers (default both). Explicit selections replace defaults.\n- [-f/--force](important) refreshes requested results even when cached entries exist. Completed writes are retained when later files fail, and any failure exits non-zero.\n- With [--ssh](important), mod paths, cache directories, and provider requests run on the target host."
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
    display: DisplayArgs,
    #[command(flatten)]
    loaders: LoaderArgs,
}

pub(super) fn run(args: CacheArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    let selected = args.items.read()?;
    selection::ensure_non_empty(&selected)?;
    let selection = SelectionInput::from_selection(selected)?;
    let mut scope = mcpm_backend::operations::mods::loading::ScopeInput::Directory {
        directory: args.directory,
        loaders: args.loaders.ids(),
        cache: Some(
            args.cache_dir
                .map(|path| ModsCacheSelection::Directory { path })
                .unwrap_or(ModsCacheSelection::Default),
        ),
    };
    let specifications = args.sources.selected()?;
    crate::commands::execution::Runtime::new()?.block_on(async {
        let executor = crate::commands::supports::mods::target::executor(&mut scope, ssh).await?;
        let output = Presentation::new(args.display);
        cache::run(
            &executor,
            scope,
            selection,
            args.writing,
            &specifications,
            output,
        )
        .await
    })
}
