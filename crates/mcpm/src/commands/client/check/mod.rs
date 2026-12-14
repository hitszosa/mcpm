//! Client resource check command selection, execution, and presentation.

// Imports

use std::{
    collections::HashSet,
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::Args;
use kacco_lib::local::mc::client::{MinecraftDirectory, MinecraftVersion};
use kacco_rich::rich;

use super::{input, platform, selector};
use crate::{
    commands::CommandOutcome,
    help::{self, Help},
    output::{
        self, OutputFormat,
        client::{
            self as client_output,
            check::{self as check_output, VersionReport},
        },
    },
};

// Private Modules

mod options;
mod progress;

fn after_help() -> clap::builder::StyledStr {
    let client = &crate::program::roots().client;
    let mut help = Help::new();
    help.section(
        "Selection",
        &rich!(
            "
            - Pass one or more `VERSION` IDs, or `--all` to verify every profile (including broken ones) without prompting.
            - Omit both in an interactive terminal to choose a version with `Up`/`Down`, `Home`/`End`, `Enter`, or `Esc`/`Ctrl-C`.
            - Duplicate version IDs are checked once in first-seen order.
            "
        ),
    );
    help.section(
        "Verification",
        &rich!(
            "
            - Read-only offline check; no files are downloaded or modified.
            - By default (unless changed in `frontend/client.toml`), `libraries`, `asset-index`, `version-jar`, and `logging` use [hash](primary) (size then SHA-1), while `assets` uses [size](primary).
            - On verification failure, writes the full report to stdout and exits with code `1`.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{client} check`
            - `{client} check 1.21.1 --strict`
            - `{client} check --all --shallow`
            - `{client} check 1.21.1 --assets hash --logging skip --json`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal and redirected stdout default): interactive selector when no version is given, progress on stderr in interactive terminals, formatted reports on stdout.
            - [JSON](primary) (`--json`): JSON array of version check reports on stdout without prompts or progress; specify `VERSION` or `--all`.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct CheckArgs {
    #[arg(
        value_name = "VERSION",
        help = help::inline(&rich!(
            "Version directory IDs; omit to select one interactively"
        ))
    )]
    versions: Vec<String>,
    #[arg(
        short = 'd',
        long,
        value_name = "PATH",
        help = help::inline(&rich!(
            "Minecraft root; defaults to the nearest `.minecraft` ancestor, or the current directory"
        ))
    )]
    directory: Option<PathBuf>,
    #[arg(
        long,
        conflicts_with = "versions",
        help = help::inline(&rich!(
            "Check every version, including broken profiles, without prompting"
        ))
    )]
    all: bool,
    #[command(flatten)]
    checks: options::OptionArgs,
}

enum CheckItem {
    Loaded(MinecraftVersion),
    LoadFailed(VersionReport),
}

pub(super) fn run(args: CheckArgs) -> Result<CommandOutcome> {
    let format = output::resolve("client check", check_output::MODE)?;
    let input = input::resolve(args.directory)?;
    let client_config = &crate::config::get().client;
    let directory =
        MinecraftDirectory::new(input.path)?.with_libraries_url(&client_config.launch.libraries_url);
    if input.inferred {
        client_output::write_inferred_root(
            &mut io::stderr().lock(),
            directory.path(),
            &crate::program::roots()
                .client
                .command("check --directory ."),
            format,
        )
        .context("failed to write Minecraft root hint")?;
    }
    let options = args.checks.selected();
    let items: Vec<CheckItem> = if args.all {
        directory
            .versions()?
            .into_iter()
            .map(CheckItem::Loaded)
            .collect()
    } else if args.versions.is_empty() {
        let versions = directory.versions()?;
        let Some(selected) = selector::select(&versions, selector::Purpose::Check)? else {
            return Ok(CommandOutcome::Completed);
        };
        versions
            .into_iter()
            .nth(selected)
            .into_iter()
            .map(CheckItem::Loaded)
            .collect()
    } else {
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        for name in args.versions {
            if !seen.insert(name.clone()) {
                continue;
            }
            match directory
                .version(&name)
                .with_context(|| format!("failed to load client version {name:?}"))
            {
                Ok(version) => items.push(CheckItem::Loaded(version)),
                Err(error) => {
                    crate::logging::record_error(&error);
                    items.push(CheckItem::LoadFailed(VersionReport::from_load_error(
                        name, options, &error,
                    )));
                }
            }
        }
        items
    };

    let loaded_count = items
        .iter()
        .filter(|item| matches!(item, CheckItem::Loaded(_)))
        .count();
    let rules = if loaded_count > 0 {
        Some(platform::current().context("failed to determine client check platform")?)
    } else {
        None
    };

    let console_mode = output::console_mode();
    let mut stdout = io::stdout().lock();
    let mut json_reports = Vec::new();
    let mut failed = 0usize;
    let mut first_console = true;
    let batch = progress::BatchProgress::new(loaded_count);

    for item in &items {
        let report = match item {
            CheckItem::Loaded(version) => {
                let rules = rules
                    .as_ref()
                    .expect("platform rules resolved when loaded_count > 0");
                let mut progress = batch.start(version.name(), directory.path());
                let raw = directory.check_with_progress(version, options, rules, |event| {
                    progress.update(event)
                });
                drop(progress);
                batch.finish_version();
                VersionReport::from_backend(&raw)
            }
            CheckItem::LoadFailed(report) => report.clone(),
        };
        if !report.intact {
            failed += 1;
        }
        if format == OutputFormat::Json {
            json_reports.push(report);
        } else {
            let first = first_console;
            first_console = false;
            batch.suspend(|| -> Result<()> {
                report
                    .write_console(&mut stdout, console_mode, first)
                    .context("failed to write client check report")?;
                stdout
                    .flush()
                    .context("failed to flush client check report")
            })?;
        }
    }
    drop(batch);

    if format == OutputFormat::Json {
        check_output::write_json(&mut stdout, &json_reports)
            .context("failed to write client check JSON report")?;
        stdout
            .flush()
            .context("failed to flush client check JSON report")?;
    }

    if failed > 0 {
        Ok(CommandOutcome::Exited(1))
    } else {
        Ok(CommandOutcome::Completed)
    }
}
