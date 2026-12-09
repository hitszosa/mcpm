//! Shared directory inputs from positional arguments and literal stdin lines.

use std::{collections::HashSet, path::PathBuf};

use anyhow::Result;

use crate::{commands::stdin, output::UsageError};

pub(super) fn directories(arguments: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    let mut directories = stdin::append(arguments)?;
    if directories.is_empty() {
        return Err(UsageError::InvalidArgument(
            "provide directories as arguments or one per stdin line".into(),
        )
        .into());
    }
    let mut seen = HashSet::new();
    directories.retain(|path| seen.insert(path.clone()));
    Ok(directories)
}
