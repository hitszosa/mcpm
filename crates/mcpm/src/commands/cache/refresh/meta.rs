//! Loader metadata refresh over cached bytes, delegating rendering to `output::cache::refresh`.

use anyhow::Result;
use clap::Args;
use kacco::operations::cache::refresh::{Meta, MetaEvent, MetaInput};
use kacco_rich::rich;

use super::Presentation;
use crate::{
    commands::{CommandOutcome, supports::mods::loaders::LoaderArgs},
    help::Help,
};

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Selection & Loaders",
        &rich!(
            "
            - Place `HASH` arguments before `meta`, pipe one BLAKE3 per nonblank stdin line, or pass `--all` (bounded `--parallelism`, default [10](primary)).
            - `--loader` and `--loaders` accept comma-separated values and may be repeated or combined (default: [forge](primary), [fabric](primary), [neoforge](primary)).
            - Existing recognition and non-recognition results are reused unless `--force` is set; selected loader results are committed together after identification succeeds.
            "
        ),
    );
    help.section(
        "Output",
        &rich!(
            "
            - Console defaults to short output for more than 3 entries; use `--short` or `--details` to override.
            - In Console mode, per-entry error chains are written to stderr and a summary line is written to stdout.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache refresh HASH1 HASH2 meta --loaders fabric,forge`
            - `{tools} cache refresh --all meta --details`
            - `{tools} cache refresh --all meta --json`
            - `printf '%s\\n' HASH1 HASH2 | {tools} cache refresh meta`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal and redirected default): prints detailed or short loader refresh results plus a final summary line.
            - [JSON](primary) (`--json`): structured refresh report object on stdout (0 bytes on stderr even on item failures).
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct MetaArgs {
    #[command(flatten)]
    loaders: LoaderArgs,
}

pub(super) async fn run(
    args: MetaArgs,
    selection: kacco::operations::cache::Selection,
    force: bool,
    parallelism: Option<usize>,
    context: &super::super::Context,
    output: &mut Presentation<'_>,
) -> Result<CommandOutcome> {
    let loaders = args.loaders.ids();
    let effective_loaders = if loaders.is_empty() {
        vec![
            "fabric".to_owned(),
            "forge".to_owned(),
            "neoforge".to_owned(),
        ]
    } else {
        loaders.clone()
    };
    let mut stream = context
        .executor()
        .await?
        .call::<Meta>(MetaInput {
            cache: context.cache.clone(),
            selection,
            loaders,
            force,
            parallelism,
        })
        .await?;
    let mut done = false;
    let mut succeeded = 0;
    let mut failed = 0;
    let is_json = output.is_json();
    while let Some(event) = stream.next().await {
        match event? {
            MetaEvent::Selected(count) => output.selected(count),
            MetaEvent::Entry { id, result } => match result {
                Ok(receipt) => {
                    succeeded += 1;
                    output.meta_succeeded(id, receipt)?;
                }
                Err(error) => {
                    failed += 1;
                    if !is_json {
                        crate::diagnostics::error(error.as_inner());
                    }
                    output.meta_failed(id, error)?;
                }
            },
            MetaEvent::Done => done = true,
        }
    }
    anyhow::ensure!(done, "missing metadata refresh completion");
    output.finish_meta(&effective_loaders, force, succeeded, failed)?;
    Ok(if failed == 0 {
        CommandOutcome::Completed
    } else {
        CommandOutcome::Exited(1)
    })
}
