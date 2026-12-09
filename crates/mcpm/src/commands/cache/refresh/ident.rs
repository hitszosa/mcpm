//! Host source refresh event consumption; credentials and all provider requests go to Host.

use anyhow::{Context, Result};
use clap::Args;
use kacco::operations::{
    cache::{
        Selection,
        refresh::{Ident, IdentEvent, IdentInput},
    },
    mods::{identification::QueryStatus, source::Configuration},
};
use kacco_rich::rich;

use super::Presentation;
use crate::{
    cli::mirror::MirrorArgs,
    commands::{CommandOutcome, source_support::SourcesArgs},
    help::Help,
};

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Selection & Sources",
        &rich!(
            "
            - Place `HASH` arguments before `ident`, pipe one BLAKE3 per nonblank stdin line, or pass `--all` (bounded `--parallelism`, default [10](primary), BLAKE3 order).
            - Select sources with `--sources` or repeated `--source` (default: [modrinth](primary), [curseforge](primary); `curseforge@KEY` uses the official API; each source may be selected once).
            - Cache files and source requests belong to the selected host.
            "
        ),
    );
    help.section(
        "Caching & Updates",
        &rich!(
            "
            - Only missing sources are queried; verified cache hits succeed without credentials or network connectivity (`--force` disables reuse).
            - Only verified positive matches are saved; unmatched and failed queries retain existing records.
            - Partial failures preserve cache hits and exit non-zero; the first failure stops subsequent work while in-flight items finish.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache refresh HASH ident`
            - `{tools} cache refresh --all ident --sources modrinth,curseforge --force`
            - `{tools} cache refresh HASH ident --source 'curseforge@KEY'`
            - `{tools} cache refresh HASH ident --json`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal and redirected default): details show current outcomes and the final saved snapshot (short mode above 3 entries), plus a final summary line.
            - [JSON](primary) (`--json`): structured refresh report object on stdout (0 bytes on stderr even on item failures).
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct IdentArgs {
    #[command(flatten)]
    sources: SourcesArgs,
    #[command(flatten)]
    mirror: MirrorArgs,
}

pub(super) async fn run(
    args: IdentArgs,
    selection: Selection,
    force: bool,
    parallelism: Option<usize>,
    context: &super::super::Context,
    output: &mut Presentation<'_>,
) -> Result<CommandOutcome> {
    let sources = args.sources.selected()?;
    let source_labels: Vec<&'static str> = sources.iter().map(Configuration::label).collect();
    let mirror_overrides = args.mirror.mirror_overrides()?;
    let mut stream = context
        .executor()
        .await?
        .call::<Ident>(IdentInput {
            cache: context.cache.clone(),
            selection,
            sources,
            force,
            parallelism,
            mirror_overrides,
        })
        .await?;
    let mut done = None;
    let mut failed = false;
    let mut publication_failed = 0;
    let is_json = output.is_json();
    while let Some(event) = stream.next().await {
        match event? {
            IdentEvent::Selected(total) => output.selected(total),
            IdentEvent::Entry { id, result } => match result {
                Ok(receipt) => {
                    if !is_json {
                        for error in receipt.errors() {
                            crate::diagnostics::error(error.as_inner());
                        }
                    }
                    failed |= receipt.overall_status() != QueryStatus::Success;
                    publication_failed += usize::from(
                        !receipt.publication_errors.is_empty() || receipt.observation.is_err(),
                    );
                    output.ident_entry(id, receipt)?;
                }
                Err(error) => {
                    if !is_json {
                        crate::diagnostics::error(error.as_inner());
                    }
                    output.ident_failed(id, error)?;
                    failed = true;
                }
            },
            IdentEvent::Done(summary) => done = Some(summary),
        }
    }
    let summary = done.context("missing source refresh completion")?;
    output.finish_ident(&source_labels, force, &summary, publication_failed)?;
    Ok(if !failed && !summary.has_failures() {
        CommandOutcome::Completed
    } else {
        CommandOutcome::Exited(1)
    })
}
