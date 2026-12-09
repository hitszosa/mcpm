//! Server-scoped archive selection over the shared execution-host digest operation.

use anyhow::Result;
use clap::Args;
use kacco::operations::mods::{digest::DigestTarget, loading::selection::SelectionInput};
use kacco_rich::rich;

use super::input::FileArgs;
use crate::{
    commands::{
        CommandOutcome,
        execution::Runtime,
        supports::mods::{digest, selection},
    },
    help::Help,
    output,
    ssh::SshArgs,
};

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Selection",
        &rich!(
            "Supply targets as positional inputs, `--file`/`--modid`/`--name`, or one per nonblank stdin line (`--input` controls interpretation). Use `-a`/`--all` for every archive in the server's `mods/` directory (`mods/` prefixes are accepted); passing no targets exits with an error."
        ),
    )
    .section(
        "Behavior",
        &rich!(
            "
            - Size and `SHA-1` are always computed; `--murmur2` adds the CurseForge-compatible fingerprint.
            - Each unique outer archive is printed once in selection order (path order for `-a`/`--all`). `-p`/`--parallelism` limits concurrent indexing and reads (default: `10`).
            - Continues after individual errors and exits non-zero if any selection or file fails.
            - With `--ssh` or a registered Remote workspace, file reads run on the target host.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): prints file size and requested digests per mod.
            - [TSV](primary) (`--tsv` or redirected stdout): 4-column TSV (`file`, `size`, `sha1`, `murmur2`); unrequested or unavailable fields are blank. `-H`/`--headers` prints column names and `--columns`/`--column` selects columns.
            - [JSON](primary) (`--json`): JSON array of digest objects (`file`, `size`, `sha1`, `murmur2`, `error`) in selection order.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct DigestArgs {
    #[command(flatten)]
    files: FileArgs,
    #[command(flatten)]
    options: digest::Options,
}

pub(super) fn run(args: DigestArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = output::resolve("mods digest", output::server::mods::digest::MODE)?;
    let (server, selected) = args.files.read()?;
    selection::ensure_non_empty(&selected)?;
    let selection = SelectionInput::from_selection(selected)?;
    Runtime::new()?.block_on(async {
        let resolved = ssh.connect_workspace(server).await?;
        digest::run(
            &resolved.executor,
            DigestTarget::Server {
                path: resolved.path,
                selection,
            },
            args.options,
            format,
        )
        .await
    })
}
