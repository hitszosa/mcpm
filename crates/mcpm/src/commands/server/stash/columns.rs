//! Command-specific Clap column sets for `stash list` and `stash info` sharing one selection implementation.

use anyhow::{Result, ensure};
use clap::Args;

use crate::output::{
    OUTPUT_OPTIONS_HEADING, TsvColumn,
    server::stash::{info::InfoColumn, list::ListColumn},
};

/// List exposes only index fields; its Clap parser and compact letters use [`ListColumn`].
#[derive(Debug, Args)]
pub(super) struct ListColumns {
    /// Select columns by letters: N=name, I=id, T=time, H=head, B=backup.
    #[arg(
        short = 'C',
        value_name = "NITHB",
        value_parser = list_letters,
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    compact: Vec<String>,
    /// Select comma-separated columns, combined with -C and --column.
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    columns: Vec<ListColumn>,
    /// Select one column; repeat to select more.
    #[arg(long, value_enum, help_heading = OUTPUT_OPTIONS_HEADING)]
    column: Vec<ListColumn>,
}

impl ListColumns {
    pub(super) fn explicit(&self) -> bool {
        explicit(&self.compact, &self.columns, &self.column)
    }

    pub(super) fn selected(&self, details: bool) -> Result<Vec<ListColumn>> {
        selected(
            &self.compact,
            &self.columns,
            &self.column,
            if details {
                ListColumn::ALL
            } else {
                ListColumn::DEFAULTS
            },
            ListColumn::letter,
        )
    }
}

/// Info exposes all summary fields independently of its per-file details option.
#[derive(Debug, Args)]
pub(super) struct InfoColumns {
    /// Select columns by letters: N=name, I=id, T=time, H=head, B=backup, P=path, C=checksum, F=files, S=size.
    #[arg(
        short = 'C',
        value_name = "NITHBPCFS",
        value_parser = info_letters,
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    compact: Vec<String>,
    /// Select comma-separated columns, combined with -C and --column.
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    columns: Vec<InfoColumn>,
    /// Select one column; repeat to select more.
    #[arg(long, value_enum, help_heading = OUTPUT_OPTIONS_HEADING)]
    column: Vec<InfoColumn>,
}

impl InfoColumns {
    pub(super) fn selected(&self) -> Result<Vec<InfoColumn>> {
        selected(
            &self.compact,
            &self.columns,
            &self.column,
            InfoColumn::ALL,
            InfoColumn::letter,
        )
    }
}

fn selected<C: TsvColumn>(
    compact: &[String],
    columns: &[C],
    column: &[C],
    defaults: &[C],
    letter: fn(C) -> char,
) -> Result<Vec<C>> {
    if !explicit(compact, columns, column) {
        return Ok(defaults.to_vec());
    }
    let selected: Vec<_> = C::ALL
        .iter()
        .copied()
        .filter(|choice| {
            columns.contains(choice)
                || column.contains(choice)
                || compact
                    .iter()
                    .any(|letters| letters.contains(letter(*choice)))
        })
        .collect();
    ensure!(!selected.is_empty(), "at least one column is required");
    Ok(selected)
}

fn explicit<C>(compact: &[String], columns: &[C], column: &[C]) -> bool {
    !compact.is_empty() || !columns.is_empty() || !column.is_empty()
}

fn list_letters(value: &str) -> Result<String, String> {
    letters(value, ListColumn::ALL, ListColumn::letter)
}

fn info_letters(value: &str) -> Result<String, String> {
    letters(value, InfoColumn::ALL, InfoColumn::letter)
}

fn letters<C: Copy>(value: &str, available: &[C], letter: fn(C) -> char) -> Result<String, String> {
    if value.is_empty()
        || !value
            .chars()
            .all(|ch| available.iter().any(|column| letter(*column) == ch))
    {
        return Err(format!(
            "expected column letters {}",
            available
                .iter()
                .map(|column| letter(*column))
                .collect::<String>()
        ));
    }
    Ok(value.into())
}
