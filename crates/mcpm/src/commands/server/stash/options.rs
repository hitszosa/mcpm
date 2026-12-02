//! Shared bounded file parallelism for stash operations; command-specific behavior stays in leaf modules.

use std::num::NonZeroUsize;

use clap::Args;

#[derive(Debug, Args)]
pub(super) struct WorkArgs {
    /// Maximum concurrent files per stage; positive (defaults to Host backend/runtime.toml).
    #[arg(long)]
    pub parallelism: Option<NonZeroUsize>,
}
