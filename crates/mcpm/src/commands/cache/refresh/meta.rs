//! Loader metadata refresh over cached bytes, with rendering delegated to display.

use super::Presentation;
use crate::{commands::supports::mods::loaders::LoaderArgs, help::Help};
use anyhow::Result;
use clap::Args;
use mcpm_rich::rich;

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
            - Console defaults to short output for more than 3 entries; use `--short` or `--details` to override (`--headers` has no effect).
            - Errors are written to stderr with their cause chain.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache refresh HASH1 HASH2 meta --loaders fabric,forge`
            - `{tools} cache refresh --all meta --details`
            - `printf '%s\\n' HASH1 HASH2 | {tools} cache refresh meta`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default) and [Raw](primary) (`--raw` or redirected stdout; silent on success, exit code 0).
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
    selection: mcpm_backend::operations::cache::Selection,
    force: bool,
    parallelism: Option<usize>,
    context: &super::super::Context,
    output: &mut Presentation<'_>,
) -> Result<()> {
    use mcpm_backend::operations::cache::refresh::{Meta, MetaEvent, MetaInput};
    let loaders = args.loaders.ids();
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
    while let Some(event) = stream.next().await {
        match event? {
            MetaEvent::Selected(count) => output.selected(count),
            MetaEvent::Entry { id, result } => {
                let receipt = output.check(id, result.map_err(|error| error.into_inner()))?;
                output.meta(&receipt)?;
            }
            MetaEvent::Done => done = true,
        }
    }
    anyhow::ensure!(done, "missing metadata refresh completion");
    Ok(())
}
