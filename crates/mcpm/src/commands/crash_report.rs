//! Commands for inspecting Minecraft crash report files.

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::Result;
use clap::{Args, Subcommand};
use kacco::operations::crashreport::{Analyse, AnalyseInput};
use kacco_rich::rich;

use crate::{
    commands::execution::Runtime,
    help::Help,
    output::{
        self, TsvArgs,
        crash_report::{INFO_MODE, InfoColumn, InfoOutput},
    },
    ssh::SshArgs,
};

fn info_after_help() -> clap::builder::StyledStr {
    let server = &crate::program::roots().server;
    let mut help = Help::new();
    help.section(
        "Output",
        &rich!(
            "
            - Extracts crash type (`watchdog`, `others`, or `unknown`), timestamp, and description.
            - Reads files on the selected host (supports `--ssh`).
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{server} crash-report info ./crash-reports/crash.txt`
            - `{server} crash-report info --tsv -H ./crash-reports/crash.txt`
            - `{server} crash-report info --tsv -H --columns type,time,description,path ./crash-reports/crash.txt`
            - `{server} crash-report info --json ./crash-reports/crash.txt`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): formatted summary fields.
            - [TSV](primary) (redirected stdout default, or `--tsv`): tab-separated `type`, `time`, `description` (optional `path`); supports `-H`/`--headers` and `--columns`/`--column`.
            - [JSON](primary) (`--json`): structured crash report object on stdout with ISO 8601 `time`.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
pub(crate) struct CrashReportArgs {
    #[command(subcommand)]
    command: CrashReportCommand,
}

#[derive(Subcommand, Debug)]
enum CrashReportCommand {
    /// Inspect a Minecraft crash report file (Console, TSV, JSON).
    Info(InfoArgs),
}

#[derive(Args, Debug)]
#[command(after_help = info_after_help())]
struct InfoArgs {
    /// Path to the Minecraft crash report file on the selected host.
    #[arg(value_name = "FILE")]
    file: PathBuf,
    #[command(flatten)]
    tsv: TsvArgs<InfoColumn>,
}

pub(crate) fn run(args: CrashReportArgs, ssh: SshArgs) -> Result<()> {
    match args.command {
        CrashReportCommand::Info(args) => run_info(args, ssh),
    }
}

fn run_info(args: InfoArgs, ssh: SshArgs) -> Result<()> {
    let format = output::resolve("crash-report info", INFO_MODE)?;
    let columns = args.tsv.selected(InfoColumn::DEFAULTS);
    let headers = args.tsv.headers();
    let runtime = Runtime::new()?;
    let analysis = runtime.block_on(async {
        let (executor, _, _) = ssh.create_executor(None).await?;
        executor
            .call::<Analyse>(AnalyseInput {
                path: args.file.clone(),
            })
            .await
    })?;
    let report = InfoOutput {
        path: &args.file,
        analysis: &analysis,
    };
    let mut stdout = io::stdout().lock();
    output::render_table(&mut stdout, &report, format, &columns, headers)?;
    stdout.flush()?;
    Ok(())
}
