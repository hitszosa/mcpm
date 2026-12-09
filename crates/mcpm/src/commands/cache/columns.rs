//! Cache column selection with explicit override of command-specific defaults.

use clap::Args;

use crate::output::{
    OUTPUT_OPTIONS_HEADING, OutputFormat, TsvHeaderArgs, cache::shared::CacheColumn,
};

#[derive(Debug, Args)]
pub(super) struct Columns {
    #[command(flatten)]
    header: TsvHeaderArgs,
    /// Select columns: B=blake3, F=file, S=size, H=sha256, T=status, M=metadatas.
    #[arg(
        short = 'C',
        value_name = "BFSHTM",
        value_parser = letters,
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
    columns: Vec<CacheColumn>,
    /// Select a column; repeat to select more.
    #[arg(long, value_enum, help_heading = OUTPUT_OPTIONS_HEADING)]
    column: Vec<CacheColumn>,
}

impl Columns {
    pub(super) fn headers(&self) -> bool {
        self.header.headers
    }

    pub(super) fn explicit(&self) -> bool {
        !self.compact.is_empty() || !self.columns.is_empty() || !self.column.is_empty()
    }

    pub(super) fn selected(&self, default: &[CacheColumn]) -> Vec<CacheColumn> {
        if !self.explicit() {
            return default.to_vec();
        }
        CacheColumn::ALL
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

pub(super) fn read_options(
    columns: &[CacheColumn],
    format: OutputFormat,
) -> kacco::operations::cache::ReadOptions {
    let has_meta = columns.contains(&CacheColumn::Metadatas);
    kacco::operations::cache::ReadOptions {
        sha256: columns.contains(&CacheColumn::Sha256),
        // JSON always needs metadata_names (observe.rs collects names without decoding when metadata_details=false).
        metadata: has_meta || format == OutputFormat::Json,
        metadata_details: has_meta && matches!(format, OutputFormat::Console | OutputFormat::Json),
    }
}

fn letters(value: &str) -> Result<String, String> {
    if value.is_empty() || !value.chars().all(|ch| "BFSHTM".contains(ch)) {
        return Err("expected column letters BFSHTM".into());
    }
    Ok(value.into())
}
