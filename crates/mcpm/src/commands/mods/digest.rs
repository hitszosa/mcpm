//! Literal file digest CLI over the shared execution-host summary flow.

use std::path::PathBuf;

use anyhow::{Result, ensure};
use clap::{Args, builder::StyledStr};
use kacco::operations::mods::digest::DigestTarget;
use kacco_rich::rich;

use crate::{
    commands::{CommandOutcome, execution::Runtime, stdin, supports::mods::digest},
    help::Help,
    output,
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Input",
        &rich!(
            "
            - Supply file paths as arguments, one per nonblank stdin line, or both (at least one file is required).
            - Paths are literal: spaces are preserved and stdin quotes are not interpreted. Duplicate paths share digest work while keeping their original output positions.
            "
        ),
    )
    .section(
        "Behavior",
        &rich!(
            "
            - Computes file size and `SHA-1` locally or on the host selected by `--ssh`, without uploading, parsing mod metadata, opening a cache, or querying remote sources.
            - `--murmur2` also computes the CurseForge-compatible fingerprint; `-p`/`--parallelism` limits concurrent unique files (default: `10`).
            - Prints results in input order and continues after individual failures; any failure exits non-zero.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): prints file size and requested digests per file.
            - [TSV](primary) (`--tsv` or redirected stdout): 4-column TSV (`file`, `size`, `sha1`, `murmur2`); unrequested or unavailable fields are blank. `-H`/`--headers` prints column names and `--columns`/`--column` selects columns.
            - [JSON](primary) (`--json`): JSON array of digest objects (`file`, `size`, `sha1`, `murmur2`, `error`) in input order.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct DigestArgs {
    /// Files; redirected stdin appends one literal file path per nonblank line.
    #[arg(value_name = "FILE", num_args = 0..)]
    files: Vec<PathBuf>,
    #[command(flatten)]
    options: digest::Options,
}

pub(super) fn run(args: DigestArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = output::resolve("mods digest", output::mods::digest::MODE)?;
    let paths = stdin::append(args.files)?;
    ensure!(
        !paths.is_empty(),
        "provide files as arguments or one per stdin line"
    );
    let runtime = Runtime::new()?;
    runtime.block_on(async {
        let (executor, _, _) = ssh.create_executor(None).await?;
        digest::run(&executor, DigestTarget::Paths { paths }, args.options, format).await
    })
}
