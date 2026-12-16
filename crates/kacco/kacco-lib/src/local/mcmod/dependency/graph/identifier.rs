//! Mod-loader-qualified dependency graph identifiers.

use std::fmt::Debug;

use crate::local::modloader::ModLoaderKind;

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct DependencyIdentifier {
    loader: ModLoaderKind,
    id: String,
}

impl Debug for DependencyIdentifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_fmt(format_args!("{}:{}", self.loader.as_str(), self.id))
    }
}

impl DependencyIdentifier {
    pub fn new(loader: ModLoaderKind, id: String) -> Self {
        Self { loader, id }
    }

    pub fn from_parts(loader: ModLoaderKind, id: String) -> Self {
        Self { loader, id }
    }

    pub fn to_string(&self) -> String {
        format!("{}:{}", self.loader.as_str(), self.id)
    }

    pub fn loader(&self) -> ModLoaderKind {
        self.loader
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}
