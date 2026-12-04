//! Server inspection flow; loader, runtime and container resolution remain on the Host.

use super::input::FileArgs;
use crate::{
    commands::supports::mods::{
        inspect::{self, Display},
        reuse::QueryArgs,
        selection,
    },
    ssh::SshArgs,
};
use anyhow::Result;
use mcpm_backend::operations::mods::loading::{
    ScopeInput, inspection::Input, selection::SelectionInput,
};
use std::num::NonZeroUsize;

pub(super) fn run(
    files: FileArgs,
    query: QueryArgs,
    parallelism: Option<NonZeroUsize>,
    display: Display<'_>,
    ssh: SshArgs,
) -> Result<()> {
    let (path, selected) = files.read()?;
    selection::ensure_non_empty(&selected)?;
    inspect::run(
        Input {
            scope: ScopeInput::Server {
                path,
                no_cache: query.no_cache,
            },
            selection: SelectionInput::from_selection(selected)?,
            parallelism,
        },
        display,
        ssh,
    )
}
