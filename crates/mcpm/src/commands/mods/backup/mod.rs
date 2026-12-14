//! Backup command dispatch; Host workflows and local presentation have independent owners.

use anyhow::Result;
use clap::{Args, Subcommand, builder::StyledStr};
use kacco_exec::service::Executor;
use kacco_rich::rich;
use tokio::sync::OnceCell;

use crate::{
    commands::{CommandOutcome, execution::Runtime},
    help::Help,
    output::{OUTPUT_OPTIONS_HEADING, TsvArgs, TsvColumn},
    ssh::SshArgs,
};

mod apply;
mod checksum;
mod create;
mod delete;
mod input;
mod verify;
mod verify_with;

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Overview",
        &rich!(
            "
            - Recursively backs up regular files, including disabled mods and non-JAR files; empty directories are omitted.
            - Backup, source, target, and cache paths belong to the execution host selected by `--ssh`.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default; also non-TTY default for `create`, `apply`, `delete`): formatted summaries and stderr progress.
            - [TSV](primary) (`verify`, `checksum`, `verify-with`; `--tsv` or redirected stdout): tab-separated rows (`-H`/`--headers` prints column names; `--columns`/`--column` select columns).
            - [JSON](primary) (`--json`): structured JSON on stdout and JSON errors on stderr.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(crate) struct BackupArgs {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Create a verified, read-only file backup (Console, JSON).
    Create(create::CreateArgs),
    /// Verify and apply a file backup to a directory (Console, JSON).
    Apply(apply::ApplyArgs),
    /// Verify one or more backups without applying them (Console, TSV, JSON).
    Verify(verify::VerifyArgs),
    /// Compute backup-compatible checksums for directories (Console, TSV, JSON).
    Checksum(checksum::ChecksumArgs),
    /// Compare a directory with backup manifests or checksums (Console, TSV, JSON).
    VerifyWith(verify_with::VerifyWithArgs),
    /// Delete one or more backups while preserving cached content (Console, JSON).
    Delete(delete::DeleteArgs),
}

/// Runs the requested `mods backup` subcommand and returns its structured [`CommandOutcome`].
///
pub(crate) fn run(args: BackupArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let context = Context {
        ssh,
        executor: OnceCell::new(),
    };
    Runtime::new()?.block_on(async {
        match args.command {
            Command::Create(args) => create::run(args, &context).await,
            Command::Apply(args) => apply::run(args, &context).await,
            Command::Verify(args) => verify::run(args, &context).await,
            Command::Checksum(args) => checksum::run(args, &context).await,
            Command::VerifyWith(args) => verify_with::run(args, &context).await,
            Command::Delete(args) => delete::run(args, &context).await,
        }
    })
}

/// Open one executor only after the leaf has collected and validated local input.
struct Context {
    ssh: SshArgs,
    executor: OnceCell<Executor>,
}

impl Context {
    async fn executor(&self) -> Result<&Executor> {
        self.executor
            .get_or_try_init(|| async {
                let (executor, _, _) = self.ssh.create_executor(None).await?;
                Ok(executor)
            })
            .await
    }
}

/// Console-only `--details` option for `[Console, JSON]` transfer commands (`create`, `apply`).
#[derive(Debug, Args)]
struct DetailsArg {
    /// Include per-file fields in Console output; ignored by JSON.
    #[arg(long, help_heading = OUTPUT_OPTIONS_HEADING)]
    details: bool,
}

/// Console `--details` combined with TSV options for tabular commands (`verify`, `checksum`, `verify-with`).
#[derive(Debug, Args)]
struct DetailsTsvArgs<C: TsvColumn> {
    /// Include per-file fields in Console output; ignored by TSV and JSON.
    #[arg(long, help_heading = OUTPUT_OPTIONS_HEADING)]
    details: bool,
    #[command(flatten)]
    tsv: TsvArgs<C>,
}
