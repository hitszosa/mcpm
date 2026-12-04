//! Ordered CLI and stdin selectors; Host resolution belongs to backend loading.

use anyhow::Result;
use mcpm_backend::operations::mods::loading::selection::Selection;
use thiserror::Error;

mod args;
pub(in crate::commands) use args::{ItemArgs, SelectionArgs};

/// Rejects an empty selection so item-scoped commands exit non-zero with usage guidance.
pub(in crate::commands) fn ensure_non_empty(selection: &Selection) -> Result<()> {
    if selection.is_empty() {
        return Err(EmptySelection.into());
    }
    Ok(())
}

#[derive(Debug, Error)]
#[error("no mods selected; pass positional queries, --file/--modid/--name, stdin lines, or -a/--all")]
struct EmptySelection;
