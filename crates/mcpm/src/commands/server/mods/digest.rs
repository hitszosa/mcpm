//! Server-scoped archive selection over the shared execution-host digest operation.

use anyhow::{Context, Result};
use clap::Args;
use mcpm_backend::operations::mods::{digest::DigestTarget, loading::selection::SelectionInput};

use super::input::FileArgs;
use crate::{
    commands::{
        execution::Runtime,
        supports::mods::{digest, selection},
    },
    help::Help,
    ssh::SshArgs,
};
use mcpm_rich::rich;

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "- [Console](important) (default in a terminal): prints file size and requested digests per mod.\n- [Raw](important) ([--raw](important) or redirected stdout): 4-column TSV ([file](important), [size](important), [sha1](important), [murmur2](important)); unrequested or unavailable fields are blank. [-H/--headers](important) adds the column header row."
        ),
    )
    .section(
        "Selection",
        &rich!(
            "Supply targets as positional inputs, [--file](important) / [--modid](important) / [--name](important), or one per nonblank stdin line ([--input](important) controls stdin interpretation). Use [-a/--all](important) for every archive in the server's mods directory. Passing no targets exits with an error. Paths are relative to the server's mods directory (mods/ prefixes are accepted)."
        ),
    )
    .section(
        "Behavior",
        &rich!(
            "- Size and SHA-1 are always computed; [--murmur2](important) adds the CurseForge-compatible fingerprint.\n- Each unique outer archive is printed once in selection order (path order for [-a/--all](important)). [-p/--parallelism](important) bounds concurrent indexing and reads (default: 10).\n- Continues after individual errors and exits non-zero if any selection or file fails.\n- With [--ssh](important) or a registered Remote workspace, file reads run on the target host."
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

pub(super) fn run(args: DigestArgs, ssh: SshArgs) -> Result<()> {
    let (server, selected) = args.files.read()?;
    selection::ensure_non_empty(&selected)?;
    let selection = SelectionInput::from_selection(selected)?;
    Runtime::new()?.block_on(async {
        let (executor, path, _) = ssh.create_executor(Some(server)).await?;
        digest::run(
            &executor,
            DigestTarget::Server {
                path: path.context("server mod digest requires a path")?,
                selection,
            },
            args.options,
        )
        .await
    })
}
