//! Column selection for remote project file lists.

use clap::{Args, ValueEnum};

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum, Debug)]
pub(super) enum Column {
    Index,
    Selected,
    Source,
    Project,
    Id,
    Name,
    Version,
    Release,
    #[value(alias = "game_versions")]
    GameVersions,
    Loaders,
    Filename,
    Size,
    Dependencies,
    Url,
}

impl Column {
    const ALL: [Self; 14] = [
        Self::Index,
        Self::Selected,
        Self::Source,
        Self::Project,
        Self::Id,
        Self::Name,
        Self::Version,
        Self::Release,
        Self::GameVersions,
        Self::Loaders,
        Self::Filename,
        Self::Size,
        Self::Dependencies,
        Self::Url,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::Selected => "selected",
            Self::Source => "source",
            Self::Project => "project",
            Self::Id => "id",
            Self::Name => "name",
            Self::Version => "version",
            Self::Release => "release",
            Self::GameVersions => "game_versions",
            Self::Loaders => "loaders",
            Self::Filename => "filename",
            Self::Size => "size",
            Self::Dependencies => "dependencies",
            Self::Url => "url",
        }
    }

    fn letter(self) -> char {
        match self {
            Self::Index => 'I',
            Self::Selected => 'S',
            Self::Source => 'O',
            Self::Project => 'P',
            Self::Id => 'F',
            Self::Name => 'N',
            Self::Version => 'V',
            Self::Release => 'R',
            Self::GameVersions => 'G',
            Self::Loaders => 'L',
            Self::Filename => 'A',
            Self::Size => 'B',
            Self::Dependencies => 'D',
            Self::Url => 'U',
        }
    }
}

#[derive(Args, Debug, Default)]
pub(super) struct ColumnArgs {
    /// Select list columns: I=index, S=selected, O=source, P=project, F=id, N=name, V=version, R=release, G=game-versions, L=loaders, A=filename, B=size, D=dependencies, U=url.
    #[arg(short = 'C', value_name = "COLUMNS", value_parser = parse_letters)]
    compact: Vec<String>,
    /// Comma-separated columns, combined with -C. Selecting columns disables TUI.
    #[arg(long, value_enum, value_delimiter = ',')]
    columns: Vec<Column>,
}

impl ColumnArgs {
    pub(super) fn is_explicit(&self) -> bool {
        !self.compact.is_empty() || !self.columns.is_empty()
    }

    pub(super) fn selected(&self) -> Vec<Column> {
        Column::ALL
            .into_iter()
            .filter(|c| {
                !self.is_explicit()
                    || self.columns.contains(c)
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
