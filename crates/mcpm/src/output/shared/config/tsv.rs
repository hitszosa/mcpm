//! TSV column specification and [`ToTsv`] projection for `mcpm [node] config [CONF] [show]`.

// Imports

use std::io::{self, Write};

use clap::ValueEnum;

use crate::output::{
    StableLabel, ToTsv, TsvColumn,
    tsv::{write_columns_header, write_columns_row},
};

use super::Show;

/// Selectable TSV columns for `config show --tsv`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum ShowColumn {
    Key,
    ValueType,
    Value,
    Redacted,
}

impl ShowColumn {
    /// Default TSV columns when neither `--columns` nor `--column` is passed.
    pub(crate) const DEFAULTS: &'static [Self] = Self::ALL;
}

impl TsvColumn for ShowColumn {
    const ALL: &'static [Self] = &[Self::Key, Self::ValueType, Self::Value, Self::Redacted];

    fn name(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::ValueType => "value_type",
            Self::Value => "value",
            Self::Redacted => "redacted",
        }
    }
}

impl ToTsv for Show<'_> {
    type Column = ShowColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        write_columns_header(out, headers, columns)?;
        for entry in &self.output.entries {
            write_columns_row(out, columns, |column| match column {
                ShowColumn::Key => entry.key.as_str(),
                ShowColumn::ValueType => entry.value_type.stable_label(),
                ShowColumn::Value => entry.tsv_value.as_str(),
                ShowColumn::Redacted => {
                    if entry.redacted {
                        "true"
                    } else {
                        "false"
                    }
                }
            })?;
        }
        Ok(())
    }
}
