//! Local client profile listing and column selection.

mod columns;
mod output;

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::Args;
use kacco_lib::local::{
    loader::LoaderKind,
    mc::client::{MinecraftDirectory, MinecraftModLoader, MinecraftVersion},
};
use kacco_rich::rich;
use thiserror::Error;

use super::{input, output as client_output};
use crate::help::{self, Help};

fn after_help() -> clap::builder::StyledStr {
    let client = &crate::program::roots().client;
    let mut help = Help::new();
    help.section(
        "Output",
        &rich!(
            "
            - Profiles are reported as [normal](primary), [broken](warning), or [failed](warning) (when loader inspection fails, exiting non-zero).
            - All columns (`index`, `name`, `state`, `loaders`, `detail`) are included unless filtered with `-C` or `--columns`.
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
            - `{client} --raw list --columns name,loaders`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): formatted profile list or selected columns.
            - [Raw](primary) (`--raw` or redirected stdout): tab-separated rows.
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
    columns: columns::ColumnArgs,
}

#[derive(Clone, Copy, Debug)]
enum State {
    Normal,
    Broken,
    Failed,
}

#[derive(Debug)]
struct Row {
    name: String,
    state: State,
    loaders: Vec<MinecraftModLoader>,
    detail: Detail,
}

#[derive(Debug)]
enum Detail {
    Description(String),
    Failure(crate::diagnostics::ErrorReport),
}

impl Detail {
    fn summary(&self) -> &str {
        match self {
            Self::Description(value) => value,
            Self::Failure(report) if report.message.is_empty() => "independent failures",
            Self::Failure(report) => &report.message,
        }
    }
}

#[derive(Debug, Error)]
enum ListError {
    #[error("failed to inspect mod loaders for {count} client profile(s)")]
    LoaderInspection { count: usize },
}

pub(super) fn run(args: ListArgs) -> Result<()> {
    let input = input::resolve(args.path)?;
    let directory = MinecraftDirectory::new(input.path)?;
    if input.inferred {
        client_output::write_inferred_root(
            &mut io::stderr().lock(),
            directory.path(),
            &crate::program::roots().client.command("list ."),
        )
        .context("failed to write Minecraft root hint")?;
    }
    let mut rows = Vec::new();
    let mut failed = 0;
    for version in directory.versions()? {
        let name = version.name().to_owned();
        let row = match version {
            MinecraftVersion::Normal(normal) => match normal.mod_loaders(LoaderKind::ALL) {
                Ok(loaders) => {
                    let detail = if loaders.is_empty() {
                        if normal.is_modded() {
                            "unrecognized"
                        } else {
                            "vanilla"
                        }
                    } else {
                        ""
                    };
                    Row {
                        name,
                        state: State::Normal,
                        loaders,
                        detail: Detail::Description(detail.to_owned()),
                    }
                }
                Err(error) => {
                    failed += 1;
                    Row {
                        name,
                        state: State::Failed,
                        loaders: Vec::new(),
                        detail: Detail::Failure(crate::diagnostics::ErrorReport::capture(&error)),
                    }
                }
            },
            MinecraftVersion::Broken(broken) => Row {
                name,
                state: State::Broken,
                loaders: Vec::new(),
                detail: Detail::Failure(crate::diagnostics::ErrorReport::capture_std(
                    broken.error(),
                )),
            },
        };
        rows.push(row);
    }
    for row in &rows {
        if let Detail::Failure(error) = &row.detail {
            crate::diagnostics::error(
                &error
                    .clone()
                    .into_error()
                    .context(format!("failed to inspect client profile {:?}", row.name)),
            );
        }
    }
    let mut stdout = io::stdout().lock();
    output::write_list(&mut stdout, &rows, &args.columns).context("failed to write client list")?;
    stdout.flush().context("failed to flush client list")?;
    if failed > 0 {
        return Err(ListError::LoaderInspection { count: failed }.into());
    }
    Ok(())
}
