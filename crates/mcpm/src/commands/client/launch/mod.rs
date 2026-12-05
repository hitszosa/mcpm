//! Client launch command orchestration and per-version failure handling.

mod options;
mod output;

use std::{collections::HashSet, io, path::PathBuf};

use anyhow::{Context, Result};
use clap::Args;
use kacco_lib::local::mc::client::{MinecraftDirectory, launch::LaunchProcess};
use kacco_rich::rich;
use thiserror::Error;

use super::{input, output as client_output, platform, selector};
use crate::help::{self, Help};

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
            - `{client} launch 1.21.1 --quick-play-multiplayer play.example.com`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): interactive selector when no version is given, formatted status lines on stdout.
            - [Raw](primary) (`--raw` or redirected stdout): tab-separated status lines without prompts; specify `VERSION`.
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

#[derive(Debug, Error)]
enum LaunchError {
    #[error("{versions} client version(s) failed to launch or exited unsuccessfully")]
    Incomplete { versions: usize },
}

pub(super) fn run(args: LaunchArgs) -> Result<()> {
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
        )
        .context("failed to write Minecraft root hint")?;
    }
    let names = if args.versions.is_empty() {
        let versions = directory.versions()?;
        let Some(selected) = selector::select(&versions, selector::Purpose::Launch)? else {
            return Ok(());
        };
        vec![versions[selected].name().to_owned()]
    } else {
        args.versions
    };
    let rules = platform::current().context("failed to determine client launch platform")?;
    let mut seen = HashSet::new();
    let mut failed = 0;
    let mut reporter = output::Reporter::new();
    let mut processes: Vec<(String, LaunchProcess)> = Vec::new();
    for name in names {
        if !seen.insert(name.clone()) {
            continue;
        }
        reporter.event(&name, output::Event::Preparing);
        let start = || -> Result<LaunchProcess> {
            let version = directory.version(&name)?;
            let options = args.options.build(&version, &rules)?;
            let plan = directory.plan_launch(&version, &options)?;
            Ok(plan.prepare()?.spawn()?)
        };
        match start()
            .with_context(|| format!("failed to launch client {:?}", client_output::text(&name)))
        {
            Ok(process) => {
                reporter.event(&name, output::Event::Started { pid: process.id() });
                processes.push((name, process));
            }
            Err(error) => {
                crate::diagnostics::error(&error);
                failed += 1;
            }
        }
    }
    // All selected versions get a launch attempt before waiting for any game.
    for (name, mut process) in processes {
        match process
            .wait()
            .with_context(|| format!("failed to wait for client {:?}", client_output::text(&name)))
        {
            Ok(status) => {
                reporter.event(&name, output::Event::Exited { status });
                failed += usize::from(!status.success());
            }
            Err(error) => {
                crate::diagnostics::error(&error);
                failed += 1;
            }
        }
    }
    reporter
        .finish()
        .context("failed to write client launch status")?;
    if failed > 0 {
        return Err(LaunchError::Incomplete { versions: failed }.into());
    }
    Ok(())
}
