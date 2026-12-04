//! Column selection for shared mod list rendering.

use clap::{Args, ValueEnum};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(super) enum Column {
    Index,
    Name,
    Modid,
    Version,
    Filename,
    Status,
    Loaders,
}

impl Column {
    pub(super) const ALL: [Self; 7] = [
        Self::Index,
        Self::Name,
        Self::Modid,
        Self::Version,
        Self::Filename,
        Self::Status,
        Self::Loaders,
    ];

    pub(super) const COUNT: usize = Self::ALL.len();

    pub(super) const DEFAULT: [Self; 6] = [
        Self::Index,
        Self::Name,
        Self::Modid,
        Self::Version,
        Self::Filename,
        Self::Loaders,
    ];

    pub(super) fn position(self) -> usize {
        self as usize
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Index => "Index",
            Self::Name => "Name",
            Self::Modid => "Mod ID",
            Self::Version => "Version",
            Self::Filename => "File",
            Self::Status => "Status",
            Self::Loaders => "Loaders",
        }
    }

    pub(super) fn raw_header(self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::Name => "name",
            Self::Modid => "modid",
            Self::Version => "version",
            Self::Filename => "filename",
            Self::Status => "status",
            Self::Loaders => "loaders",
        }
    }

    fn letter(self) -> char {
        match self {
            Self::Index => 'I',
            Self::Name => 'N',
            Self::Modid => 'M',
            Self::Version => 'V',
            Self::Filename => 'F',
            Self::Status => 'S',
            Self::Loaders => 'L',
        }
    }
}

#[derive(Args, Debug)]
pub(super) struct ColumnArgs {
    /// Select columns by letters: I=index, N=name, M=modid, V=version, F=filename, S=status, L=loaders.
    #[arg(short = 'C', value_name = "INMVFSL", value_parser = parse_letters)]
    compact: Vec<String>,
    /// Select comma-separated columns, combined with -C and --column.
    #[arg(long, value_enum, value_delimiter = ',', value_name = "COLUMNS")]
    columns: Vec<Column>,
    /// Select one column; repeat to select multiple columns.
    #[arg(long, value_enum, value_name = "COLUMN")]
    column: Vec<Column>,
}

impl ColumnArgs {
    pub(super) fn selected(&self) -> Vec<Column> {
        let default = self.compact.is_empty() && self.columns.is_empty() && self.column.is_empty();
        if default {
            return Column::DEFAULT.to_vec();
        }
        Column::ALL
            .into_iter()
            .filter(|column| {
                self.columns.contains(column)
                    || self.column.contains(column)
                    || self
                        .compact
                        .iter()
                        .any(|letters| letters.contains(column.letter()))
            })
            .collect()
    }
}

fn parse_letters(value: &str) -> Result<String, String> {
    if value.is_empty()
        || !value
            .chars()
            .all(|letter| Column::ALL.iter().any(|column| column.letter() == letter))
    {
        return Err("expected column letters I, N, M, V, F, S, L (for example INMVFSL)".into());
    }
    Ok(value.to_owned())
}
