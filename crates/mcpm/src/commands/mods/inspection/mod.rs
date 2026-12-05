//! Shared file-command flow over typed Host inspection, without local/SSH business branches.

use crate::{
    commands::supports::mods::{
        inspect::{self, Display},
        loaders::LoaderArgs,
        selection,
    },
    ssh::SshArgs,
};
use anyhow::Result;
use mcpm_backend::operations::mods::loading::{
    ScopeInput,
    inspection::Input,
    selection::{Selection, SelectionInput},
};
use mcpm_lib::local::cache::mods::ModsCacheSelection;
use std::{num::NonZeroUsize, path::PathBuf};

pub(super) fn run(
    selected: Selection,
    directory: PathBuf,
    loaders: LoaderArgs,
    cache: Option<ModsCacheSelection>,
    parallelism: Option<NonZeroUsize>,
    display: Display<'_>,
    ssh: SshArgs,
) -> Result<()> {
    selection::ensure_non_empty(&selected)?;
    inspect::run(
        Input {
            scope: ScopeInput::Directory {
                directory,
                loaders: loaders.ids(),
                cache,
            },
            selection: SelectionInput::from_selection(selected)?,
            parallelism,
        },
        display,
        ssh,
    )
}
