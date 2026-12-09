//! Column selection for remote project search lists.

use clap::Args;

pub(super) use crate::output::shared::source::search::SearchColumn as Column;
use crate::output::OUTPUT_OPTIONS_HEADING;

#[derive(Args, Debug)]
pub(super) struct ColumnArgs {
    /// List columns: I=index, O=source, N=name, S=slug, P=project ID, D=summary, U=url. Disables default TUI.
    #[arg(
        short = 'C',
        value_name = "IONSPDU",
        value_parser = parse_letters,
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    compact: Vec<String>,
    /// Comma-separated list columns; combined with -C and --column. Disables default TUI.
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        value_name = "COLUMNS",
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    columns: Vec<Column>,
    /// Select one list column; repeat to select more. Disables default TUI.
    #[arg(
        long,
        value_enum,
        value_name = "COLUMN",
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    column: Vec<Column>,
}

impl ColumnArgs {
    pub(super) fn is_explicit(&self) -> bool {
        !self.compact.is_empty() || !self.columns.is_empty() || !self.column.is_empty()
    }

    pub(super) fn selected(&self, include_source_by_default: bool) -> Vec<Column> {
        Column::ALL
            .into_iter()
            .filter(|column| {
                if !self.is_explicit() {
                    include_source_by_default || *column != Column::Source
                } else {
                    self.columns.contains(column)
                        || self.column.contains(column)
                        || self.compact.iter().any(|s| s.contains(column.letter()))
                }
            })
            .collect()
    }
}

fn parse_letters(value: &str) -> Result<String, String> {
    if value.is_empty() || !value.chars().all(|ch| "IONSPDU".contains(ch)) {
        return Err("expected column letters I, O, N, S, P, D, U (for example INP)".into());
    }
    Ok(value.to_owned())
}
