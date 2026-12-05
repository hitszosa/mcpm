//! CLI concurrency policy for inspection directory scans and lazy name/ID indexes.

use std::num::NonZeroUsize;

use clap::Args;

#[derive(Args, Debug)]
pub(in crate::commands) struct LoadingArgs {
    /// Parallel file reads for --all and directory indexing by modid/name (local or remote).
    /// Multiple independent file inputs are processed sequentially; this option does not parallelize them.
    #[arg(short = 'p', long, value_name = "COUNT")]
    parallelism: Option<NonZeroUsize>,
}

impl LoadingArgs {
    pub(in crate::commands) fn parallelism(&self) -> Option<NonZeroUsize> {
        self.parallelism
    }
}
