//! Column selection for remote project file lists.

use clap::Args;

pub(super) use crate::output::shared::source::files::FilesColumn as Column;
use crate::output::OUTPUT_OPTIONS_HEADING;

#[derive(Args, Debug, Default)]
pub(super) struct ColumnArgs {
    /// Select list columns: I=index, S=selected, O=source, P=project, F=id, N=name, V=version, R=release, G=game_versions, L=loaders, A=filename, B=size, D=dependencies, U=url.
    #[arg(
        short = 'C',
        value_name = "COLUMNS",
        value_parser = parse_letters,
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    compact: Vec<String>,
    /// Comma-separated columns, combined with -C and --column. Disables default TUI.
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        help_heading = OUTPUT_OPTIONS_HEADING
    )]
    columns: Vec<Column>,
    /// Select one column; repeat to select more. Disables default TUI.
    #[arg(long, value_enum, help_heading = OUTPUT_OPTIONS_HEADING)]
    column: Vec<Column>,
}

impl ColumnArgs {
    pub(super) fn is_explicit(&self) -> bool {
        !self.compact.is_empty() || !self.columns.is_empty() || !self.column.is_empty()
    }

    pub(super) fn selected(&self) -> Vec<Column> {
        Column::ALL
            .into_iter()
            .filter(|c| {
                !self.is_explicit()
                    || self.columns.contains(c)
                    || self.column.contains(c)
                    || self.compact.iter().any(|s| s.contains(c.letter()))
            })
            .collect()
    }
}

fn parse_letters(value: &str) -> Result<String, String> {
    if value.is_empty() || !value.chars().all(|c| "ISOPFNVRGLABDU".contains(c)) {
        return Err("expected column letters ISOPFNVRGLABDU".into());
    }
    Ok(value.to_owned())
}
