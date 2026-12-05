//! Typed comparison target inputs and one directory calculation shared by all targets.

use std::{collections::HashSet, io, num::NonZeroUsize, path::PathBuf};

use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum, builder::StyledStr};
use mcpm_backend::operations::mods::backup::{
    Target, VerifyWith, VerifyWithEvent, VerifyWithInput,
};
use mcpm_rich::rich;

use super::DisplayArgs;
use crate::{commands::stdin, display::backup::Presentation, help::Help};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Targets",
        &rich!(
            "
            - Provide `MODS_DIR` and at least one `--backup`/`--backups` or `--checksum`/`--checksums` target (checksums must be 64 lowercase hex characters).
            - Nonblank stdin lines append literal targets (preserving spaces and quotes) and require `--input backup` or `--input checksum`; types are never inferred.
            - Identical targets of the same type are compared once, ordered `--backup`, `--backups`, `--checksum`, `--checksums`, then stdin.
            "
        ),
    )
    .section(
        "Comparison",
        &rich!(
            "
            - Hashes `MODS_DIR` once using backup checksum rules without consulting a cache or writing files; `-p`/`--parallelism` limits concurrent files (default: `10`).
            - `--backup` validates only the manifest without reading `data/` (use `backup verify` to verify the backup itself) and reports missing, unexpected, and changed files on mismatch; bare checksums compare checksums only.
            - Continues after individual target failures; any mismatch or failure exits non-zero.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): per-target status, checksums, and file differences on manifest mismatch; `--details` additionally lists computed directory files.
            - [Raw](primary) (`--raw` or redirected stdout): 6-column TSV (`target_type`, `target`, `directory`, `status`, `expected_checksum`, `actual_checksum`); `status` is `match`, `mismatch`, or `failed`, and unavailable checksums are blank. `-H`/`--headers` prints column names.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct VerifyWithArgs {
    /// Directory whose files are compared with the selected expectations.
    #[arg(value_name = "MODS_DIR")]
    directory: PathBuf,
    /// Select one backup directory; repeat to compare more. Commas are literal.
    #[arg(long, value_name = "BACKUP")]
    backup: Vec<PathBuf>,
    /// Select comma-separated backup directories; combined with --backup.
    #[arg(long, value_name = "BACKUPS", value_delimiter = ',')]
    backups: Vec<PathBuf>,
    /// Select one backup-compatible checksum; repeat to compare more.
    #[arg(long, value_name = "CHECKSUM")]
    checksum: Vec<String>,
    /// Select comma-separated checksums; combined with --checksum.
    #[arg(long, value_name = "CHECKSUMS", value_delimiter = ',')]
    checksums: Vec<String>,
    /// Interpret stdin lines as backup paths or checksums; required for nonempty stdin.
    #[arg(long, value_name = "TYPE")]
    input: Option<InputType>,
    /// Maximum concurrent files in the directory; use 1 for sequential processing.
    #[arg(short = 'p', long, value_name = "COUNT")]
    parallelism: Option<NonZeroUsize>,
    #[command(flatten)]
    display: DisplayArgs,
}

pub(super) async fn run(args: VerifyWithArgs, context: &super::Context) -> Result<()> {
    let targets = targets(&args)?;
    let mut stream = context
        .executor()
        .await?
        .call::<VerifyWith>(VerifyWithInput {
            directory: args.directory.clone(),
            targets,
            parallelism: args.parallelism,
        })
        .await?;
    let mut display = Presentation::new(
        io::stdout().lock(),
        args.display.details,
        args.display.headers,
    );
    let mut computed = None;
    let mut summary = None;
    while let Some(event) = stream.next().await {
        match event? {
            VerifyWithEvent::Progress(event) => display.event(event.into())?,
            VerifyWithEvent::Computed(result) => computed = result,
            VerifyWithEvent::Item { target, result } => {
                display.compared(
                    (target.kind(), &target.value()),
                    &args.directory,
                    computed.as_ref(),
                    result.as_ref().and_then(|result| result.as_ref().ok()),
                )?;
                if let Some(Err(error)) = result {
                    crate::diagnostics::error(&error.into_inner());
                }
            }
            VerifyWithEvent::ComputationFailed(error) => {
                crate::diagnostics::error(&error.into_inner())
            }
            VerifyWithEvent::Finished { failed, mismatched } => {
                summary = Some((failed, mismatched))
            }
        }
    }
    let (failed, mismatched) = summary.context("backup comparison ended without a summary")?;
    ensure!(
        failed == 0 && mismatched == 0,
        "{mismatched} targets did not match; {failed} targets could not be compared"
    );
    Ok(())
}

fn targets(args: &VerifyWithArgs) -> Result<Vec<Target>> {
    let mut targets: Vec<_> = args
        .backup
        .iter()
        .chain(&args.backups)
        .cloned()
        .map(Target::Backup)
        .chain(
            args.checksum
                .iter()
                .chain(&args.checksums)
                .cloned()
                .map(Target::Checksum),
        )
        .collect();
    let lines = stdin::lines()?;
    if !lines.is_empty() {
        let input = args
            .input
            .context("nonempty stdin requires --input backup or --input checksum")?;
        targets.extend(lines.into_iter().map(|value| match input {
            InputType::Backup => Target::Backup(value.into()),
            InputType::Checksum => Target::Checksum(value),
        }));
    }
    ensure!(
        !targets.is_empty(),
        "provide at least one --backup, --checksum or explicitly typed stdin target"
    );
    let mut seen = HashSet::new();
    targets.retain(|target| seen.insert(target.clone()));
    Ok(targets)
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum InputType {
    Backup,
    Checksum,
}
