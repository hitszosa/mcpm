//! Client launch command orchestration and per-version lifecycle reporting.

// Imports

use std::{collections::HashSet, io, path::PathBuf, process::ExitStatus};

use anyhow::{Context, Result};
use clap::Args;
use kacco_lib::local::mc::client::{MinecraftDirectory, launch::LaunchProcess};
use kacco_rich::rich;

use super::{input, platform, selector};
use crate::{
    commands::CommandOutcome,
    display::style::text,
    help::{self, Help},
    output::{
        self, ConsoleMode, OutputFormat, ToConsole,
        client::{
            self as client_output,
            launch::{self as launch_output, LaunchEvent},
        },
    },
};

// Private Modules

mod options;

fn after_help() -> clap::builder::StyledStr {
    let client = &crate::program::roots().client;
    let mut help = Help::new();
    help.section(
        "Selection & Execution",
        &rich!(
            "
            - Pass one or more `VERSION` IDs, or omit them in an interactive terminal to choose one with `Up`/`Down`, `Home`/`End`, `Enter`, or `Esc`/`Ctrl-C`.
            - Multiple selected versions are started in order before waiting for each process to exit; duplicate IDs are launched once.
            - Defaults for `--java`, `--java-version-check`, `--username`, and `--verify` come from `frontend/client.toml`.
            "
        ),
    );
    help.section(
        "Directories & Verification",
        &rich!(
            "
            - By default, each version uses its own version directory as its game directory; pass `--shared-game-directory` to share the Minecraft root instead.
            - Relative paths for `--libraries-directory`, `--assets-directory`, `--client-jar`, and `--natives-directory` resolve against the Minecraft root.
            - Pre-launch `--verify` checks standard cache and JAR locations; [it cannot be combined with custom](warning) `--libraries-directory`, `--assets-directory`, or `--client-jar`.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{client} launch`
            - `{client} launch 1.21.1 --username Steve --max-memory 4096`
            - `{client} launch 1.21.1 --verify default --java /path/to/java`
            - `{client} launch 1.21.1 --game-output null`
            - `{client} launch 1.21.1 --json`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal and redirected stdout default): interactive selector when no version is given, formatted status lines on stdout; `--game-output` defaults to `inherit`.
            - [JSON](primary) (`--json`): real-time NDJSON lifecycle events on stdout; `--game-output` defaults to `null` and cannot be set to `inherit`; specify `VERSION`.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct LaunchArgs {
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
    #[command(flatten)]
    options: options::OptionArgs,
}

/// Remembers stdout write failures while still reaping every child already launched so a broken
/// pipe never orphans running game processes.
struct LaunchReporter {
    format: OutputFormat,
    console_mode: ConsoleMode,
    error: Option<io::Error>,
}

impl LaunchReporter {
    fn new(format: OutputFormat) -> Self {
        Self {
            format,
            console_mode: output::console_mode(),
            error: None,
        }
    }

    fn emit(&mut self, event: &LaunchEvent<'_>) {
        if self.error.is_some() {
            return;
        }
        let mut stdout = io::stdout().lock();
        let result = match self.format {
            OutputFormat::Json => launch_output::write_event(&mut stdout, event),
            OutputFormat::Console => event.to_console(&mut stdout, self.console_mode),
            OutputFormat::Tsv | OutputFormat::Tui => {
                unreachable!("client launch supports only Console and Json")
            }
        };
        if let Err(error) = result {
            self.error = Some(error);
        }
    }

    fn finish(self) -> io::Result<()> {
        self.error.map_or(Ok(()), Err)
    }
}

pub(super) fn run(args: LaunchArgs) -> Result<CommandOutcome> {
    let format = output::resolve("client launch", launch_output::MODE)?;
    let game_output = args.options.resolve_game_output(format)?;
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
                .command("launch --directory ."),
            format,
        )
        .context("failed to write Minecraft root hint")?;
    }
    let names = if args.versions.is_empty() {
        let versions = directory.versions()?;
        let Some(selected) = selector::select(&versions, selector::Purpose::Launch)? else {
            return Ok(CommandOutcome::Completed);
        };
        vec![versions[selected].name().to_owned()]
    } else {
        args.versions
    };
    let rules = platform::current().context("failed to determine client launch platform")?;
    let mut seen = HashSet::new();
    let mut attempted = 0usize;
    let mut failed = 0usize;
    let mut single_status: Option<ExitStatus> = None;
    let mut reporter = LaunchReporter::new(format);
    let mut processes: Vec<(String, u32, LaunchProcess)> = Vec::new();

    for name in names {
        if !seen.insert(name.clone()) {
            continue;
        }
        attempted += 1;
        reporter.emit(&LaunchEvent::Preparing { version: &name });
        let start = || -> Result<LaunchProcess> {
            let version = directory.version(&name)?;
            let options = args.options.build(&version, &rules, game_output)?;
            let plan = directory.plan_launch(&version, &options)?;
            Ok(plan.prepare()?.spawn()?)
        };
        match start().with_context(|| format!("failed to launch client {:?}", text(&name))) {
            Ok(process) => {
                let pid = process.id();
                reporter.emit(&LaunchEvent::Started {
                    version: &name,
                    pid,
                });
                processes.push((name, pid, process));
            }
            Err(error) => {
                if format == OutputFormat::Json {
                    crate::logging::record_error(&error);
                    let error_json = crate::diagnostics::to_error_json(&error);
                    reporter.emit(&LaunchEvent::Failed {
                        version: &name,
                        pid: None,
                        error: &error_json,
                    });
                } else {
                    crate::diagnostics::error(&error);
                }
                failed += 1;
            }
        }
    }

    // All selected versions get a launch attempt before waiting for any game.
    for (name, pid, mut process) in processes {
        match process
            .wait()
            .with_context(|| format!("failed to wait for client {:?}", text(&name)))
        {
            Ok(status) => {
                reporter.emit(&LaunchEvent::Exited {
                    version: &name,
                    pid,
                    status,
                });
                single_status = Some(status);
                if !status.success() {
                    failed += 1;
                }
            }
            Err(error) => {
                if format == OutputFormat::Json {
                    crate::logging::record_error(&error);
                    let error_json = crate::diagnostics::to_error_json(&error);
                    reporter.emit(&LaunchEvent::Failed {
                        version: &name,
                        pid: Some(pid),
                        error: &error_json,
                    });
                } else {
                    crate::diagnostics::error(&error);
                }
                failed += 1;
            }
        }
    }

    reporter
        .finish()
        .context("failed to write client launch status")?;

    if attempted == 1
        && let Some(status) = single_status
    {
        return Ok(match launch_output::passthrough_exit_code(status) {
            None => CommandOutcome::Completed,
            Some(code) => CommandOutcome::Exited(code),
        });
    }
    if failed > 0 {
        Ok(CommandOutcome::Exited(1))
    } else {
        Ok(CommandOutcome::Completed)
    }
}
