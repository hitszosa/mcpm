//! Re-exports generic managed configuration overrides specialized for [`super::NodeConfig`].

pub use crate::local::managed::overrides::ConfigurationShortcut;
pub(super) use crate::local::managed::overrides::{ConfigFields, Field, FieldValue, Mode};

/// Launch-only or initialization overrides validated against [`super::NodeConfig`].
pub type NodeOverrides =
    crate::local::managed::overrides::ConfigurationOverrides<super::NodeConfig>;
