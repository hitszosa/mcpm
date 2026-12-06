//! Re-exports generic managed configuration overrides specialized for [`super::ServerConfig`].

pub use crate::local::managed::overrides::ConfigurationShortcut;
pub(super) use crate::local::managed::overrides::{
    ConfigFields, Field, FieldValue, Mode, Scalar, decode_named_scalar, parse_named_scalar,
};

/// Launch-only overrides validated against [`super::ServerConfig`].
pub type ConfigurationOverrides =
    crate::local::managed::overrides::ConfigurationOverrides<super::ServerConfig>;
