//! Stash CLI routing and execution-location resolution; each leaf owns its arguments and presentation.

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context as _, Result};
use clap::{Args, Subcommand, builder::StyledStr};
use kacco_exec::service::Executor;
use kacco_rich::rich;

use crate::{
    commands::{CommandOutcome, execution::Runtime},
    help::{self, Help},
    output::{self, OutputFormat, server::stash as stash_output},
    ssh::SshArgs,
};

mod columns;
mod create;
mod delete;
mod info;
mod input;
mod list;
mod options;
mod query;
mod rename;
mod status;
mod switch;
mod verify;

pub(super) fn run(args: StashArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let (command_name, mode_spec) = match &args.command {
        Command::Create(_) => ("stash create", stash_output::create::MODE),
        Command::Switch(_) => ("stash switch", stash_output::switch::MODE),
        Command::Status(_) => ("stash status", stash_output::status::MODE),
        Command::List(_) => ("stash list", stash_output::list::MODE),
        Command::Info(_) => ("stash info", stash_output::info::MODE),
        Command::Rename(_) => ("stash rename", stash_output::rename::MODE),
        Command::Delete(_) => ("stash delete", stash_output::delete::MODE),
        Command::Verify(_) => ("stash verify", stash_output::verify::MODE),
    };
    let format = output::resolve(command_name, mode_spec)?;
    let runtime = Runtime::new()?;
    runtime.block_on(async {
        let resolved = ssh.connect_workspace(args.server).await?;
        let context = Context {
            path: resolved.path,
            format,
            executor: resolved.executor,
        };
        let mut out = io::stdout().lock();
        let outcome = match args.command {
            Command::Create(args) => create::run(args, &context, &mut out).await?,
            Command::Switch(args) => switch::run(args, &context, &mut out).await?,
            Command::Status(args) => status::run(args, &context, &mut out).await?,
            Command::List(args) => list::run(args, &context, &mut out).await?,
            Command::Info(args) => info::run(args, &context, &mut out).await?,
            Command::Rename(args) => rename::run(args, &context, &mut out).await?,
            Command::Delete(args) => delete::run(args, &context, &mut out).await?,
            Command::Verify(args) => verify::run(args, &context, &mut out).await?,
        };
        out.flush().context("failed to flush stash output")?;
        Ok(outcome)
    })
}

/// Canonical categorized subcommand layout for `stash`.
const HELP_GROUPS: help::SubcommandGroups = &[
    ("Snapshots", &["create", "switch", "rename", "delete"]),
    ("Inspection", &["status", "list", "info", "verify"]),
    ("Other", &["help"]),
];

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Scope",
        &rich!(
            "
            - Snapshots include every regular file in `mods/`, including disabled mods and non-JAR files; empty directories are omitted.
            - Keep `mods/` stable while creating or switching snapshots; [interrupted operations do not recover automatically](warning).
            "
        ),
    );
    help.section(
        "Storage",
        &rich!(
            "Backup manifests reference file contents in the server-local stash cache; keep the stash directory together with its backups."
        ),
    );
    help.section(
        "Server Location",
        &rich!(
            "Explicit `--ssh` selects the remote host; otherwise workspace registration selects local or remote execution."
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary): terminal default for all subcommands, and plain-text non-TTY default for `create`, `switch`, `status`, `rename`, `delete`, and `verify`.
            - [TSV](primary) (`list` and `info` only, `--tsv` or redirected stdout default): tab-separated rows with `-H`/`--headers` and `-C`/`--columns`/`--column`.
            - [JSON](primary) (`--json`): structured JSON on stdout and JSON errors on stderr.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(defer(|cmd| help::Layout::new().subcommands(HELP_GROUPS).footer(after_help()).apply(cmd)))]
pub(super) struct StashArgs {
    /// Server directory on the owning host, or a registered Remote workspace.
    #[arg(
        short = 's',
        long,
        global = true,
        default_value = ".",
        value_name = "PATH",
        help_heading = "Stash options"
    )]
    server: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Save changed or untracked mods and advance HEAD (Console, JSON).
    Create(create::CreateArgs),
    /// Verify a snapshot, then replace mods and advance HEAD (Console, JSON).
    Switch(switch::SwitchArgs),
    /// Compare mods against HEAD; clean/modified/untracked are successful results (Console, JSON).
    Status(status::StatusArgs),
    /// List saved versions, newest first; HEAD marks the baseline only (Console, TSV, JSON).
    List(list::ListArgs),
    /// Read selected indices and manifests; --details lists files in Console and JSON (Console, TSV, JSON).
    Info(info::InfoArgs),
    /// Change one name without changing UUID, time, backup or HEAD (Console, JSON).
    Rename(rename::RenameArgs),
    /// Delete selected snapshots, preserving mods and the content cache (Console, JSON).
    Delete(delete::DeleteArgs),
    /// Fully verify saved snapshots without modifying files or HEAD (Console, JSON).
    Verify(verify::VerifyArgs),
}

/// Family-wide CLI settings and resolved execution target; no storage lease is held here.
struct Context {
    path: PathBuf,
    format: OutputFormat,
    executor: Executor,
}
