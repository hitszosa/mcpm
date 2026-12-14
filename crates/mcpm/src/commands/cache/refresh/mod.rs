//! Ordered batch refresh of independent Loader and source snapshots on cached bytes.

use std::io::Write;

use anyhow::Result;
use clap::{Args, Subcommand};
use kacco_rich::rich;

use super::{batch::Parallelism, input::Inputs};
use crate::{
    commands::CommandOutcome,
    help::{self, Help},
};

mod ident;
mod meta;
mod output;
use output::Presentation;

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Selection & Parallelism",
        &rich!(
            "
            - Place `HASH` arguments before `meta` or `ident`, pipe one BLAKE3 per nonblank stdin line, or pass `--all` (conflicts with `HASH` and nonblank stdin; empty `--all` succeeds).
            - Explicit `HASH` inputs run sequentially in first-seen order; `--all` uses `--parallelism` (default [10](primary); `1` for sequential) and retains BLAKE3 order.
            - `--all`, `--force`, `--short`, `--details`, and `--parallelism` may appear before or after `meta`/`ident`.
            "
        ),
    );
    help.section(
        "Output & Errors",
        &rich!(
            "
            - Console switches to one-line summaries when more than 3 entries are selected (override with `--short` or `--details`, configurable in `frontend/cli.toml`), and always prints a final summary line.
            - A failed entry stops new work while in-flight operations finish and completed writes remain; Console reports error chains on stderr while JSON embeds full diagnostics in stdout with 0 bytes on stderr.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache refresh --all meta`
            - `{tools} cache refresh HASH ident --source modrinth`
            - `{tools} cache refresh --all meta --json`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal and redirected default): prints detailed or short entry results plus a final summary line.
            - [JSON](primary) (`--json`): structured refresh report object on stdout.
            - Cache paths and source requests belong to the selected host.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(subcommand_precedence_over_arg = true, after_help = after_help())]
pub(super) struct RefreshArgs {
    #[command(flatten)]
    inputs: Inputs,
    #[command(flatten)]
    parallelism: Parallelism,
    #[arg(
        long,
        global = true,
        help = help::inline(&rich!(
            "Recompute selected results even when current cached results exist"
        ))
    )]
    force: bool,
    #[arg(
        long,
        global = true,
        conflicts_with = "short",
        help = help::inline(&rich!(
            "Show full Console details even when more than three entries are selected"
        ))
    )]
    details: bool,
    #[arg(
        long,
        global = true,
        conflicts_with = "details",
        help = help::inline(&rich!(
            "Show only BLAKE3 and status on one Console line per entry"
        ))
    )]
    short: bool,
    #[command(subcommand)]
    command: RefreshCommand,
}

impl RefreshArgs {
    pub(super) fn command_name(&self) -> &'static str {
        match &self.command {
            RefreshCommand::Meta(_) => "cache refresh meta",
            RefreshCommand::Ident(_) => "cache refresh ident",
        }
    }
}

#[derive(Debug, Subcommand)]
enum RefreshCommand {
    /// Refresh mod loader metadata (Console, JSON); defaults to forge, fabric, neoforge.
    Meta(meta::MetaArgs),
    /// Refresh remote source identification (Console, JSON); defaults to modrinth, curseforge.
    Ident(ident::IdentArgs),
}

pub(super) async fn run(
    args: RefreshArgs,
    context: &super::Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let inputs = args.inputs.read()?;
    let parallelism = args
        .parallelism
        .selected(inputs.is_all())
        .map(std::num::NonZeroUsize::get);
    let mut output = Presentation::new(out, context.format, args.short, args.details);
    match args.command {
        RefreshCommand::Meta(command) => {
            meta::run(
                command,
                inputs.into(),
                args.force,
                parallelism,
                context,
                &mut output,
            )
            .await
        }
        RefreshCommand::Ident(command) => {
            ident::run(
                command,
                inputs.into(),
                args.force,
                parallelism,
                context,
                &mut output,
            )
            .await
        }
    }
}
