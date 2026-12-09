//! Present lightweight host inventory, confirming only after the operation has released its lease.

use std::io::Write;

use anyhow::Result;
use clap::builder::StyledStr;
use kacco::operations::server::stash::{List, ListInput};
use kacco_rich::rich;

use super::{Context, columns, query};
use crate::{
    commands::CommandOutcome,
    help::Help,
    output::{
        self, OUTPUT_OPTIONS_HEADING, OutputFormat, TsvHeaderArgs,
        server::stash::list as stash_list,
    },
};

pub(super) async fn run(
    list: ListArgs,
    context: &Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let columns = list.columns.selected(list.details)?;
    let result = context
        .executor
        .call::<List>(ListInput {
            path: context.path.clone(),
        })
        .await?;
    let mut errors = Vec::new();
    let head = query::observed_head(result.head, &mut errors);
    let mut entries = Vec::new();
    for entry in result.entries {
        match entry {
            Ok(entry) => entries.push(stash_list::Row {
                head: head.map(|head| head == Some(entry.stash.id)),
                stash: entry.stash,
                backup_path: entry.backup_path,
            }),
            Err(error) => errors.push(error.into_inner()),
        }
    }
    entries.sort_by(|a, b| {
        b.stash
            .created_at
            .cmp(&a.stash.created_at)
            .then_with(|| a.stash.id.cmp(&b.stash.id))
    });
    let should_render = context.format != OutputFormat::Console
        || crate::commands::confirm::reading(entries.len(), "stashes")?;
    if should_render {
        let model = stash_list::Output {
            entries: &entries,
            columns: &columns,
            labeled: list.details || list.columns.explicit(),
        };
        output::render_table(out, &model, context.format, &columns, list.header.headers)?;
    }
    out.flush()?;
    if let Some(error) = output::json::fold_errors(errors) {
        return Err(error);
    }
    Ok(CommandOutcome::Completed)
}

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Lists saved snapshots newest first without hashing `mods/` or inspecting backup manifests; `HEAD` marks the baseline only.
            - Default columns: `name`, `time`, `head`. Available columns: `name`, `id`, `time`, `head`, `backup`.
            - `--details` selects all lightweight columns unless columns are explicitly specified.
            - Console prompts `Y/n` before displaying more than `80` entries by default (configurable in `frontend/cli.toml`).
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): compact list (`name`, `time`, `HEAD`) or labeled fields with `--details`/explicit columns.
            - [TSV](primary) (`--tsv` or redirected stdout default): tab-separated rows in column order; `-H`/`--headers` prints column names and `-C`/`--columns`/`--column` select columns.
            - [JSON](primary) (`--json`): JSON array of snapshot objects (`id`, `name`, `created_at`, `backup_id`, `head`, `backup_path`).
            "
        ),
    );
    help.finish()
}

#[derive(Debug, clap::Args)]
#[command(after_help = after_help())]
pub(super) struct ListArgs {
    #[command(flatten)]
    header: TsvHeaderArgs,
    #[command(flatten)]
    columns: columns::ListColumns,
    /// Show all lightweight fields unless columns are explicitly selected.
    #[arg(long, help_heading = OUTPUT_OPTIONS_HEADING)]
    details: bool,
}
