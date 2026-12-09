//! CLI policy for applying verified backup content with lazy cache fallback for missing files.

use std::{
    io::{self, Write},
    num::NonZeroUsize,
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use kacco::operations::mods::backup::{Apply, ApplyInput, PublicationEvent};
use kacco_lib::local::mcmod::backup::Event;
use kacco_rich::rich;

use super::DetailsArg;
use crate::{
    commands::{CommandOutcome, cache_support::FileStrategy},
    help::Help,
    output::{
        self, OutputFormat,
        mods::backup::{
            apply as apply_out,
            shared::{FileProgress, write_stage_done},
        },
        render_console_json,
    },
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Verification & Fallback",
        &rich!(
            "
            - Verifies the manifest checksum, file set, file sizes, and full BLAKE3 hashes before applying; empty directories are not restored.
            - Uses `data/` files from the backup first. Only missing files fall back to `--cache-dir` (default: `~/.mcpm/cache/mods`); complete backups and empty manifests never open a cache.
            - Corrupt, unreadable, or unexpected backup files are errors without cache fallback. Required cache files must already exist and pass verification; `apply` never initializes, repairs, or populates a cache.
            "
        ),
    )
    .section(
        "Replacement & Transfer",
        &rich!(
            "
            - `TARGET` must be absent or empty with an existing parent. `-f`/`--force` replaces a nonempty directory, removes extra files, and still runs full verification.
            - Files are prepared and verified in a sibling staging directory before replacement; the previous directory is kept until publication succeeds, with rollback on ordinary publication failure.
            - Backup, target, and fallback cache directories must not overlap; symbolic links and special backup files are rejected.
            - `--mode` defaults to `copy` (writable files). `hard-link` shares write protection with the backup or cache source; `prefer-hard-link` falls back only when hard links are unsupported. `-p`/`--parallelism` limits concurrent files per stage (default: `10`).
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on TTY and non-TTY): per-stage progress (TTY) and apply summary; `--details` adds per-file fields.
            - [JSON](primary) (`--json`): JSON object containing `operation`, `destination`, `checksum`, summary counts/sizes, `from_backup`, `from_cache`, and `files`.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct ApplyArgs {
    /// Existing backup directory containing manifest.mcbackup; missing data files use the cache.
    backup: PathBuf,
    /// Destination directory; its parent must exist.
    target: PathBuf,
    /// Fallback content cache; defaults to global (~/.mcpm/cache/mods). Opened only for missing files.
    #[arg(long, value_name = "PATH")]
    cache_dir: Option<PathBuf>,
    /// Copy, require a hard link, or copy when hard links are unsupported.
    #[arg(long, value_enum)]
    mode: Option<FileStrategy>,
    /// Replace the entire nonempty target directory after verification succeeds.
    #[arg(short = 'f', long)]
    force: bool,
    /// Maximum concurrent files in each stage; use 1 for sequential processing.
    #[arg(short = 'p', long, value_name = "COUNT")]
    parallelism: Option<NonZeroUsize>,
    #[command(flatten)]
    display: DetailsArg,
}

pub(super) async fn run(args: ApplyArgs, context: &super::Context) -> Result<CommandOutcome> {
    let format = output::resolve("mods backup apply", apply_out::MODE)?;
    let mut stream = context
        .executor()
        .await?
        .call::<Apply>(ApplyInput {
            backup: args.backup,
            target: args.target,
            cache_dir: args.cache_dir,
            mode: args.mode.map(Into::into),
            force: args.force,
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
            PublicationEvent::Finished { outcome, .. } => result = Some(outcome),
        }
    }
    progress.clear();
    let outcome = result.context("backup application ended without a result")?;
    let report = apply_out::Output {
        outcome: &outcome,
        details: args.display.details,
    };
    render_console_json(&mut out, &report, format)?;
    out.flush()?;
    Ok(CommandOutcome::Completed)
}
