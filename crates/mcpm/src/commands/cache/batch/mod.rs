//! CLI parallelism selection; execution and first-failure scheduling belong to Host refresh operations.

use clap::Args;
use std::num::NonZeroUsize;

#[derive(Debug, Args)]
pub(super) struct Parallelism {
    /// Maximum concurrent cache entries with --all; explicit HASH inputs stay sequential.
    #[arg(long, global = true, value_name = "COUNT")]
    parallelism: Option<NonZeroUsize>,
}

impl Parallelism {
    pub(super) fn selected(&self, all: bool) -> Option<NonZeroUsize> {
        if all {
            self.parallelism
        } else {
            Some(NonZeroUsize::new(1).expect("1 is nonzero"))
        }
    }
}
