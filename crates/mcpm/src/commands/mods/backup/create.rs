//! CLI policy for creating a content-only Mod backup through the library workflow.

use std::{io, num::NonZeroUsize, path::PathBuf};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use mcpm_backend::operations::mods::backup::{
    Create, CreateInput, CreateStorage, PublicationEvent,
};
use mcpm_rich::rich;

use super::DisplayArgs;
use crate::{
    commands::cache_support::FileStrategy,
    display::backup::{self as display, Presentation},
    help::Help,
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - `SOURCE` must exist; `BACKUP` must be absent or empty with an existing parent. Source, backup, and cache directories must not overlap.
            - Recursively includes every regular file, including disabled mods and non-JAR files. Empty directories are omitted; symbolic links, special files, and invalid paths are rejected.
            - Imports source content into the cache without computing `meta` or `ident`. Source files and required cache entries must pass full BLAKE3 verification; independent source files remain writable.
            - Full backups export read-only `data/` files using `--mode` (default: `hard-link`; `prefer-hard-link` falls back to `copy` only when hard links are unsupported). `-p`/`--parallelism` limits concurrent files per stage (default: `10`).
            - Failed backups are discarded while completed cache imports remain; corrupt cache contents are never repaired automatically.
            "
        ),
    )
    .section(
        "Cache-Only Mode",
        &rich!(
            "
            - `--cache-only` writes only `manifest.mcbackup` without `data/` and conflicts with an explicit `--mode`.
            - [Manifest-only backups depend on the referenced cache contents](warning): cache cleanup, loss, or corruption can make restoration impossible, and copying the manifest does not copy content or prevent cache removal. Empty manifests have no cache dependency.
            - Cache-dependency notices are written to stderr, including in Raw mode and with logging disabled.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): per-stage progress and backup summary; `--details` adds per-file fields.
            - [Raw](primary) (`--raw` or redirected stdout): single-row 9-column TSV (`operation`, `destination`, `files`, `size`, `actual_size`, `shared_size`, `checksum`, `copied`, `hard_linked`); `-H`/`--headers` prints column names.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct CreateArgs {
    /// Existing directory whose files will be backed up recursively.
    source: PathBuf,
    /// New or empty backup directory; its parent must exist.
    backup: PathBuf,
    /// Copy, require a hard link, or copy when hard links are unsupported.
    #[arg(long, value_enum)]
    mode: Option<FileStrategy>,
    /// Save only the manifest; restoring requires cache contents, which cleanup or loss may remove.
    #[arg(long, conflicts_with = "mode")]
    cache_only: bool,
    /// Content cache; explicit directories must already be initialized.
    #[arg(long, value_name = "PATH")]
    cache_dir: Option<PathBuf>,
    /// Maximum concurrent files in each stage; use 1 for sequential processing.
    #[arg(short = 'p', long, value_name = "COUNT")]
    parallelism: Option<NonZeroUsize>,
    #[command(flatten)]
    display: DisplayArgs,
}

pub(super) async fn run(args: CreateArgs, context: &super::Context) -> Result<()> {
    if args.cache_only {
        display::cache_only_warning()?;
    }
    let mut stream = context
        .executor()
        .await?
        .call::<Create>(CreateInput {
            source: args.source,
            backup: args.backup,
            storage: if args.cache_only {
                CreateStorage::CacheOnly
            } else {
                CreateStorage::Full(args.mode.map(Into::into))
            },
            cache_dir: args.cache_dir,
            parallelism: args.parallelism,
        })
        .await?;
    let mut display = Presentation::new(
        io::stdout().lock(),
        args.display.details,
        args.display.headers,
    );
    let mut result = None;
    while let Some(event) = stream.next().await {
        match event? {
            PublicationEvent::Progress(event) => display.event(event.into())?,
            PublicationEvent::Finished { outcome, cache } => result = Some((outcome, cache)),
        }
    }
    let (outcome, cache) = result.context("backup creation ended without a result")?;
    display.finish(&outcome)?;
    if args.cache_only {
        display::cache_only_created(
            &cache.context("cache-only backup creation ended without a cache location")?,
            outcome.manifest().files().is_empty(),
        )?;
    }
    Ok(())
}
