//! Shared bounded file parallelism for stash operations; command-specific behavior stays in leaf modules.

use std::num::NonZeroUsize;

use clap::Args;
use kacco_rich::rich;

use crate::help;

#[derive(Debug, Args)]
pub(super) struct WorkArgs {
    #[arg(
        long,
        help = help::inline(&rich!(
            "Maximum concurrent files per stage; positive integer (defaults to host `backend/runtime.toml`)"
        ))
    )]
    pub parallelism: Option<NonZeroUsize>,
}
