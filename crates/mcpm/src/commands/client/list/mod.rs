//! Local client profile listing and column selection.

// Imports

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::Args;
use kacco_lib::local::{
    loader::LoaderKind,
    mc::client::{MinecraftDirectory, MinecraftVersion},
};
use kacco_rich::rich;

use super::input;
use crate::{
    commands::CommandOutcome,
    help::{self, Help},
    output::{
        self, OUTPUT_OPTIONS_HEADING, OutputFormat, TsvColumn, TsvColumnsArgs, TsvHeaderArgs,
        client::{
            self as client_output,
            list::{self as list_output, ListColumn, ProfileEntry},
        },
    },
};

fn after_help() -> clap::builder::StyledStr {
    let client = &crate::program::roots().client;
    let mut help = Help::new();
    help.section(
        "Output",
        &rich!(
            "
            - Profiles are reported as [normal](primary), [broken](warning), or [failed](warning) (when loader inspection fails, exiting non-zero).
            - All columns (`index`, `name`, `state`, `loaders`, `detail`) are included unless filtered with `-C`, `--columns`, or `--column`.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{client} list`
            - `{client} list ~/.minecraft`
            - `{client} list -C NSL`
            - `{client} list --tsv -H --columns name,loaders`
            - `{client} list --json`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): formatted profile list or selected columns.
            - [TSV](primary) (redirected stdout default, or `--tsv`): tab-separated rows; supports `-H`/`--headers`, `-C`, `--columns`, and `--column`.
            - [JSON](primary) (`--json`): JSON array of profile objects on stdout.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct ListArgs {
    #[arg(
        value_name = "PATH",
        help = help::inline(&rich!(
            "Minecraft root; defaults to the nearest `.minecraft` ancestor, or the current directory. Pass `.` explicitly to force the current directory"
        ))
    )]
    path: Option<PathBuf>,
    #[command(flatten)]
    columns: ListColumnArgs,
}

#[derive(Args, Debug)]
struct ListColumnArgs {
    #[command(flatten)]
    header: TsvHeaderArgs,
    /// Select list columns: I=index, N=name, S=state, L=loaders, D=detail.
    #[arg(
        short = 'C',
        value_name = "COLUMNS",
        value_parser = parse_letters,
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    compact: Vec<String>,
    #[command(flatten)]
    tsv_columns: TsvColumnsArgs<ListColumn>,
}

impl ListColumnArgs {
    fn headers(&self) -> bool {
        self.header.headers
    }

    fn is_explicit(&self) -> bool {
        !self.compact.is_empty() || self.tsv_columns.is_explicit()
    }

    fn selected(&self) -> Vec<ListColumn> {
        if !self.is_explicit() {
            return ListColumn::DEFAULTS.to_vec();
        }
        ListColumn::ALL
            .iter()
            .copied()
            .filter(|column| {
                self.tsv_columns.columns.contains(column)
                    || self.tsv_columns.column.contains(column)
                    || self.compact.iter().any(|s| s.contains(column.letter()))
            })
            .collect()
    }
}

fn parse_letters(value: &str) -> Result<String, String> {
    if value.is_empty() || !value.chars().all(|c| "INSLD".contains(c)) {
        return Err("expected column letters INSLD".into());
    }
    Ok(value.to_owned())
}

pub(super) fn run(args: ListArgs) -> Result<CommandOutcome> {
    let format = output::resolve("client list", list_output::MODE)?;
    let input = input::resolve(args.path)?;
    let directory = MinecraftDirectory::new(input.path)?;
    if input.inferred {
        client_output::write_inferred_root(
            &mut io::stderr().lock(),
            directory.path(),
            &crate::program::roots().client.command("list ."),
            format,
        )
        .context("failed to write Minecraft root hint")?;
    }
    let mut entries = Vec::new();
    let mut failed_diagnostics = Vec::new();
    for (idx, version) in directory.versions()?.into_iter().enumerate() {
        let index = idx + 1;
        let entry = match version {
            MinecraftVersion::Normal(normal) => match normal.mod_loaders(LoaderKind::ALL) {
                Ok(loaders) => ProfileEntry::from_normal(index, &normal, &loaders),
                Err(error) => {
                    let error_json = crate::diagnostics::to_error_json(&error);
                    let entry = ProfileEntry::from_failed(index, &normal, error_json);
                    failed_diagnostics.push((entry.name.clone(), error));
                    entry
                }
            },
            MinecraftVersion::Broken(broken) => ProfileEntry::from_broken(index, &broken),
        };
        entries.push(entry);
    }
    let selected = args.columns.selected();
    let explicit_columns = args.columns.is_explicit().then_some(selected.as_slice());
    let model = list_output::Output {
        entries: &entries,
        explicit_columns,
    };
    let mut stdout = io::stdout().lock();
    output::render_table(
        &mut stdout,
        &model,
        format,
        &selected,
        args.columns.headers(),
    )
    .context("failed to write client list")?;
    stdout.flush().context("failed to flush client list")?;

    if failed_diagnostics.is_empty() {
        return Ok(CommandOutcome::Completed);
    }
    if format != OutputFormat::Json {
        for (name, error) in failed_diagnostics {
            crate::diagnostics::error(
                &error.context(format!("failed to inspect client profile {name:?}")),
            );
        }
    }
    Ok(CommandOutcome::Exited(1))
}
