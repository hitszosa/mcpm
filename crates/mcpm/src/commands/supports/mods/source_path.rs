//! Shared archive path display options for mod commands.

use std::path::Path;

use clap::{Args, ValueEnum};

#[derive(Args, Debug)]
pub(in crate::commands) struct PathArgs {
    /// Show the innermost filename, full archive chain, or outer filename.
    #[arg(long, value_enum, default_value = "full", value_name = "STYLE")]
    path_style: PathStyle,
}

impl PathArgs {
    /// A remote filename is already parsed on its owning platform.
    pub(super) fn parts_with_filename(
        &self,
        outer: &Path,
        nested: &[String],
        filename: &str,
    ) -> Vec<String> {
        match self.path_style {
            PathStyle::Inner => vec![
                nested
                    .last()
                    .map(|member| member.rsplit('/').next().unwrap_or(member).to_owned())
                    .unwrap_or_else(|| filename.to_owned()),
            ],
            PathStyle::Full => std::iter::once(outer.display().to_string())
                .chain(nested.iter().cloned())
                .collect(),
            PathStyle::Outer => vec![filename.to_owned()],
        }
    }
}

#[derive(Clone, Copy, ValueEnum, Debug)]
enum PathStyle {
    Inner,
    Full,
    Outer,
}
