//! Stash CLI routing and execution-location resolution; each leaf owns its arguments and presentation.

use std::{
    fmt::Write as _,
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context as _, Result};
use clap::{Args, Subcommand, builder::StyledStr};
use mcpm_exec::service::Executor;
use mcpm_rich::rich;

use crate::{
    commands::execution::Runtime,
    help::{self, Help},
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

pub(super) fn run(args: StashArgs, ssh: SshArgs) -> Result<()> {
    let runtime = Runtime::new()?;
    runtime.block_on(async {
        let (executor, path, _) = ssh.create_executor(Some(args.server)).await?;
        let context = Context {
            path: path.context("stash requires a server path")?,
            headers: args.headers,
            executor,
        };
        let mut out = io::stdout().lock();
        match args.command {
            Command::Create(args) => create::run(args, &context, &mut out).await?,
            Command::Switch(args) => switch::run(args, &context, &mut out).await?,
            Command::Status(args) => status::run(args, &context, &mut out).await?,
            Command::List(args) => list::run(args, &context, &mut out).await?,
            Command::Info(args) => info::run(args, &context, &mut out).await?,
            Command::Rename(args) => rename::run(args, &context, &mut out).await?,
            Command::Delete(args) => delete::run(args, &context, &mut out).await?,
            Command::Verify(args) => verify::run(args, &context, &mut out).await?,
        }
        out.flush().context("failed to flush stash output")
    })
}

/// Canonical categorized subcommand layout for `stash`.
pub(super) const HELP_GROUPS: &[(&str, &[&str])] = &[
    ("Snapshots", &["create", "switch", "rename", "delete"]),
    ("Inspection", &["status", "list", "info", "verify"]),
    ("Other", &["help"]),
];

pub(super) fn configure(command: clap::Command) -> clap::Command {
    let styles = crate::theme::get().clap_styles();
    let grouped = help::grouped_subcommands(command.styles(styles.clone()), HELP_GROUPS);
    let sections = grouped.get_after_help().cloned().unwrap_or_default();
    let placeholder = styles.get_placeholder();
    let mut template = StyledStr::new();
    let _ = write!(
        template,
        "{{before-help}}{{about-with-newline}}\n{{usage-heading}} {{usage}} {}<COMMAND>{}\n\n",
        placeholder.render(),
        placeholder.render_reset()
    );
    let _ = write!(template, "{}", sections.ansi());
    template.push_str("\n\n{all-args}{after-help}");
    grouped.after_help(after_help()).help_template(template)
}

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
            "Console; Raw TSV with `--raw` or redirected stdout (`--headers` adds column names)."
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(defer(configure))]
pub(super) struct StashArgs {
    /// Server directory on the owning host, or a registered Remote workspace.
    #[arg(
        long,
        global = true,
        default_value = ".",
        value_name = "PATH",
        help_heading = "Stash options"
    )]
    server: PathBuf,
    /// Include Raw TSV column headers; ignored in Console.
    #[arg(long, global = true, help_heading = "Stash options")]
    headers: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Save changed or untracked mods and advance HEAD (Console, Raw).
    Create(create::CreateArgs),
    /// Verify a snapshot, then replace mods and advance HEAD (Console, Raw).
    Switch(switch::SwitchArgs),
    /// Compare mods against HEAD; clean/modified/untracked are successful results (Console, Raw).
    Status(status::StatusArgs),
    /// List saved versions, newest first; HEAD marks the baseline only (Console, Raw).
    List(list::ListArgs),
    /// Read selected indices and manifests; --details lists files in Console (Console, Raw).
    Info(info::InfoArgs),
    /// Change one name without changing UUID, time, backup or HEAD (Console, Raw).
    Rename(rename::RenameArgs),
    /// Delete selected snapshots, preserving mods and the content cache (Console, Raw).
    Delete(delete::DeleteArgs),
    /// Fully verify saved snapshots without modifying files or HEAD (Console, Raw).
    Verify(verify::VerifyArgs),
}

/// Family-wide CLI settings and resolved execution target; no storage lease is held here.
struct Context {
    path: PathBuf,
    headers: bool,
    executor: Executor,
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use clap::ColorChoice;

    use super::*;

    #[test]
    fn help_groups_cover_all_stash_subcommands_and_preserve_after_help() {
        let mut command = crate::cli::command(crate::program::Program::Mcpm, ColorChoice::Never);
        command.build();
        let stash = command
            .find_subcommand_mut("stash")
            .expect("mcpm must define stash subcommand");
        let actual: HashSet<&str> = stash
            .get_subcommands()
            .map(clap::Command::get_name)
            .filter(|name| *name != "help")
            .collect();
        let mut grouped = HashSet::new();
        for (_, names) in HELP_GROUPS {
            for &name in *names {
                if name == "help" {
                    continue;
                }
                assert!(
                    grouped.insert(name),
                    "duplicate stash subcommand {name:?} in HELP_GROUPS"
                );
            }
        }
        assert_eq!(
            grouped, actual,
            "stash HELP_GROUPS must match all visible stash subcommands exactly"
        );

        let rendered = stash.render_long_help().to_string();
        assert!(rendered.contains("Snapshots:"));
        assert!(rendered.contains("Inspection:"));
        assert!(rendered.contains("Scope:"));
        assert!(rendered.contains("Modes:"));
    }
}
