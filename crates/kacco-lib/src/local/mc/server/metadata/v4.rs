//! Read-only legacy V4 DTOs for server registration migration to V5.

use serde::Deserialize;

use super::nonempty_string;

/// V4 server registration document; read-only migration input.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MinecraftServerMetadataV4 {
    #[serde(rename = "version")]
    _version: u32,
    #[serde(deserialize_with = "nonempty_string")]
    pub(super) minecraft_version: String,
    pub(super) loader: ServerLoaderV4,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ServerLoaderV4 {
    #[serde(rename = "type", deserialize_with = "nonempty_string")]
    pub(super) loader_type: String,
    #[serde(default)]
    pub(super) version: Option<String>,
}
