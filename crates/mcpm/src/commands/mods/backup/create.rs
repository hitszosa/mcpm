//! CLI policy for creating a content-only Mod backup through the library workflow.

use std::{
    io::{self, Write},
    num::NonZeroUsize,
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use kacco::operations::mods::backup::{
    Create, CreateInput, CreateStorage, PublicationEvent,
};
use kacco_lib::local::mcmod::backup::Event;
use kacco_rich::rich;

use super::DetailsArg;
use crate::{
    commands::{CommandOutcome, cache_support::FileStrategy},
    help::Help,
    output::{
        self, OutputFormat,
        mods::backup::{
            create as create_out,
            shared::{FileProgress, write_stage_done},
        },
        render_console_json,
    },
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
            - In Console mode, cache-dependency notices are written to stderr; in JSON mode, `storage: \"cache_only\"` and `cache_dir` are returned in the stdout JSON object and stderr stays empty.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on TTY and non-TTY): per-stage progress (TTY) and backup summary; `--details` adds per-file fields.
            - [JSON](primary) (`--json`): JSON object containing `operation`, `storage`, `destination`, `cache_dir`, `checksum`, summary counts/sizes, and `files`.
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
    display: DetailsArg,
}

pub(super) async fn run(args: CreateArgs, context: &super::Context) -> Result<CommandOutcome> {
    let format = output::resolve("mods backup create", create_out::MODE)?;
    if args.cache_only && format == OutputFormat::Console {
        create_out::write_cache_only_warning()?;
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
    let mut out = io::stdout().lock();
    let mut progress = FileProgress::default();
    let mut result = None;
    while let Some(event) = stream.next().await {
        match event? {
            PublicationEvent::Progress(event) => {
                let event: Event = event.into();
                progress.event(event);
                if let Event::StageDone(stage) = event
                    && format == OutputFormat::Console
                {
                    write_stage_done(&mut out, stage, output::console_mode())?;
                }
            }
            PublicationEvent::Finished { outcome, cache } => result = Some((outcome, cache)),
        }
    }
    progress.clear();
    let (outcome, cache) = result.context("backup creation ended without a result")?;
    let cache_path = if args.cache_only {
        Some(cache.context("cache-only backup creation ended without a cache location")?)
    } else {
        None
    };
    let report = create_out::Output {
        outcome: &outcome,
        cache_dir: cache_path.as_deref(),
        details: args.display.details,
    };
    render_console_json(&mut out, &report, format)?;
    out.flush()?;
    if let Some(cache_path) = cache_path
        && format == OutputFormat::Console
    {
        create_out::write_cache_only_created(&cache_path, outcome.manifest().files().is_empty())?;
    }
    Ok(CommandOutcome::Completed)
}
