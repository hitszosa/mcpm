//! Typed comparison target inputs and one directory calculation shared by all targets.

use std::{
    collections::HashSet,
    io::{self, Write},
    num::NonZeroUsize,
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Args, ValueEnum, builder::StyledStr};
use kacco::operations::mods::backup::{
    Target, VerifyWith, VerifyWithEvent, VerifyWithInput,
};
use kacco_lib::local::mcmod::backup::Event;
use kacco_rich::rich;

use super::DetailsTsvArgs;
use crate::{
    commands::{CommandOutcome, stdin},
    diagnostics,
    help::Help,
    output::{
        self, OutputFormat, UsageError, json,
        mods::backup::{
            shared::{FileProgress, write_stage_done},
            verify_with::{self as verify_with_out, VerifyWithColumn},
        },
        tsv::write_columns_header,
    },
};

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
            - Continues after individual target failures; any mismatch or failure writes the full report to stdout and exits `1`.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): per-target status, checksums, and file differences on manifest mismatch; `--details` additionally lists computed directory files.
            - [TSV](primary) (`--tsv` or redirected stdout): 6 default columns (`target_type`, `target`, `directory`, `status`, `expected_checksum`, `actual_checksum`), optional `missing`, `unexpected`, `changed`, and `error`; `status` is `match`, `mismatch`, or `failed`, and unavailable fields are blank. `-H`/`--headers` prints column names and `--columns`/`--column` select columns.
            - [JSON](primary) (`--json`): JSON array of per-target objects (`target_type`, `target`, `directory`, `status`, `expected_checksum`, `actual_checksum`, `differences`, `error`); mismatches and failures embed details in stdout with empty stderr.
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
    display: DetailsTsvArgs<VerifyWithColumn>,
}

pub(super) async fn run(args: VerifyWithArgs, context: &super::Context) -> Result<CommandOutcome> {
    let format = output::resolve("mods backup verify-with", verify_with_out::MODE)?;
    let columns = args.display.tsv.selected(VerifyWithColumn::DEFAULTS);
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

    let mut out = io::stdout().lock();
    let mut progress = FileProgress::default();
    let mut computed = None;
    let mut deferred_targets = Vec::new();
    let mut collected = Vec::new();
    let mut summary = None;
    let mut first = true;

    while let Some(event) = stream.next().await {
        match event? {
            VerifyWithEvent::Progress(event) => {
                let event: Event = event.into();
                progress.event(event);
                if let Event::StageDone(stage) = event
                    && format == OutputFormat::Console
                {
                    write_stage_done(&mut out, stage, output::console_mode())?;
                }
            }
            VerifyWithEvent::Computed(result) => computed = result,
            VerifyWithEvent::Item { target, result } => {
                progress.clear();
                let Some(result) = result else {
                    // Backend emits `Item { result: None }` before `ComputationFailed(err)`;
                    // defer rendering until the computation error arrives so every item carries it.
                    deferred_targets.push(target);
                    continue;
                };
                match format {
                    OutputFormat::Json => {
                        let stored = match result {
                            Ok(comparison) => (target, Some(comparison), None),
                            Err(error) => {
                                let inner = error.into_inner();
                                crate::logging::record_error(&inner);
                                let err_json = diagnostics::to_error_json(&inner);
                                (target, None, Some(err_json))
                            }
                        };
                        collected.push(stored);
                    }
                    OutputFormat::Console => {
                        let inner_err = result.as_ref().err().map(|e| e.as_inner());
                        let entry = verify_with_out::Entry {
                            target: &target,
                            directory: &args.directory,
                            computed: computed.as_ref(),
                            comparison: result.as_ref().ok(),
                            error: inner_err,
                            error_json: None,
                        };
                        entry.write_console(
                            &mut out,
                            output::console_mode(),
                            args.display.details,
                            first,
                        )?;
                        first = false;
                        out.flush()?;
                        if let Err(error) = result {
                            diagnostics::error(&error.into_inner());
                        }
                    }
                    OutputFormat::Tsv => {
                        if first {
                            write_columns_header(&mut out, args.display.tsv.headers(), &columns)?;
                            first = false;
                        }
                        let inner_err = result.as_ref().err().map(|e| e.as_inner());
                        let entry = verify_with_out::Entry {
                            target: &target,
                            directory: &args.directory,
                            computed: computed.as_ref(),
                            comparison: result.as_ref().ok(),
                            error: inner_err,
                            error_json: None,
                        };
                        entry.write_tsv_row(&mut out, &columns)?;
                        out.flush()?;
                        if let Err(error) = result {
                            diagnostics::error(&error.into_inner());
                        }
                    }
                    OutputFormat::Tui => unreachable!("rejected by ModeSpec"),
                }
            }
            VerifyWithEvent::ComputationFailed(error) => {
                progress.clear();
                let inner = error.into_inner();
                match format {
                    OutputFormat::Json => {
                        crate::logging::record_error(&inner);
                        let err_json = diagnostics::to_error_json(&inner);
                        for target in deferred_targets.drain(..) {
                            collected.push((target, None, Some(err_json.clone())));
                        }
                    }
                    OutputFormat::Console => {
                        for target in deferred_targets.drain(..) {
                            let entry = verify_with_out::Entry {
                                target: &target,
                                directory: &args.directory,
                                computed: None,
                                comparison: None,
                                error: Some(&inner),
                                error_json: None,
                            };
                            entry.write_console(
                                &mut out,
                                output::console_mode(),
                                args.display.details,
                                first,
                            )?;
                            first = false;
                        }
                        out.flush()?;
                        diagnostics::error(&inner);
                    }
                    OutputFormat::Tsv => {
                        for target in deferred_targets.drain(..) {
                            if first {
                                write_columns_header(
                                    &mut out,
                                    args.display.tsv.headers(),
                                    &columns,
                                )?;
                                first = false;
                            }
                            let entry = verify_with_out::Entry {
                                target: &target,
                                directory: &args.directory,
                                computed: None,
                                comparison: None,
                                error: Some(&inner),
                                error_json: None,
                            };
                            entry.write_tsv_row(&mut out, &columns)?;
                        }
                        out.flush()?;
                        diagnostics::error(&inner);
                    }
                    OutputFormat::Tui => unreachable!("rejected by ModeSpec"),
                }
            }
            VerifyWithEvent::Finished { failed, mismatched } => {
                summary = Some((failed, mismatched))
            }
        }
    }

    progress.clear();
    // Defensive flush if deferred items were never followed by `ComputationFailed`.
    if !deferred_targets.is_empty() {
        match format {
            OutputFormat::Json => {
                for target in deferred_targets.drain(..) {
                    collected.push((target, None, None));
                }
            }
            OutputFormat::Console => {
                for target in deferred_targets.drain(..) {
                    let entry = verify_with_out::Entry {
                        target: &target,
                        directory: &args.directory,
                        computed: None,
                        comparison: None,
                        error: None,
                        error_json: None,
                    };
                    entry.write_console(
                        &mut out,
                        output::console_mode(),
                        args.display.details,
                        first,
                    )?;
                    first = false;
                }
                out.flush()?;
            }
            OutputFormat::Tsv => {
                for target in deferred_targets.drain(..) {
                    if first {
                        write_columns_header(&mut out, args.display.tsv.headers(), &columns)?;
                        first = false;
                    }
                    let entry = verify_with_out::Entry {
                        target: &target,
                        directory: &args.directory,
                        computed: None,
                        comparison: None,
                        error: None,
                        error_json: None,
                    };
                    entry.write_tsv_row(&mut out, &columns)?;
                }
                out.flush()?;
            }
            OutputFormat::Tui => unreachable!("rejected by ModeSpec"),
        }
    }

    let (failed, mismatched) = summary.context("backup comparison ended without a summary")?;
    if format == OutputFormat::Json {
        let entries: Vec<_> = collected
            .iter()
            .map(|(target, comparison, error_json)| verify_with_out::Entry {
                target,
                directory: &args.directory,
                computed: computed.as_ref(),
                comparison: comparison.as_ref(),
                error: None,
                error_json: error_json.clone(),
            })
            .collect();
        let report = verify_with_out::Output {
            items: &entries,
            details: false,
        };
        json::write_value(&mut out, &report)?;
        out.flush()?;
    }

    Ok(if failed == 0 && mismatched == 0 {
        CommandOutcome::Completed
    } else {
        CommandOutcome::Exited(1)
    })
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
        let Some(input) = args.input else {
            return Err(UsageError::InvalidArgument(
                "nonempty stdin requires --input backup or --input checksum".into(),
            )
            .into());
        };
        targets.extend(lines.into_iter().map(|value| match input {
            InputType::Backup => Target::Backup(value.into()),
            InputType::Checksum => Target::Checksum(value),
        }));
    }
    if targets.is_empty() {
        return Err(UsageError::InvalidArgument(
            "provide at least one --backup, --checksum or explicitly typed stdin target".into(),
        )
        .into());
    }
    let mut seen = HashSet::new();
    targets.retain(|target| seen.insert(target.clone()));
    Ok(targets)
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum InputType {
    Backup,
    Checksum,
}
