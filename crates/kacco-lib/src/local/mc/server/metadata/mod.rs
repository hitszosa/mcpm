//! Sole local registration codec: closed V5 typed loader identities and read-only V1–V4 adaptation.

use std::{io::Write, path::Path};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::MinecraftServerError;
use crate::local::loader::LoaderKind;

mod v3;
mod v4;

/// Format emitted for newly persisted local server metadata.
pub const SERVER_METADATA_VERSION: u32 = 5;

/// Current in-memory registration. Legacy documents normalize to this format on read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MinecraftServerMetadata {
    pub version: u32,
    pub minecraft_version: String,
    pub loader: ServerLoader,
}

impl<'de> Deserialize<'de> for MinecraftServerMetadata {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        DecodedMetadata::deserialize(deserializer).map(|document| document.metadata)
    }
}

/// Strongly typed server loader identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerLoader {
    Vanilla,
    Unrecognized,
    Known { kind: LoaderKind, version: String },
}

impl ServerLoader {
    /// Returns the built-in loader kind and its declared version when known.
    pub fn known(&self) -> Option<(LoaderKind, &str)> {
        match self {
            Self::Known { kind, version } => Some((*kind, version.as_str())),
            Self::Vanilla | Self::Unrecognized => None,
        }
    }
}

impl Serialize for ServerLoader {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (loader_type, version) = match self {
            Self::Vanilla => ("vanilla", None),
            Self::Unrecognized => ("unrecognized", None),
            Self::Known { kind, version } => {
                if !is_clean_nonempty(version) {
                    return Err(serde::ser::Error::custom(
                        "loader version must be nonempty without leading or trailing whitespace",
                    ));
                }
                (kind.as_str(), Some(version.as_str()))
            }
        };
        #[derive(Serialize)]
        struct Document<'a> {
            #[serde(rename = "type")]
            loader_type: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            version: Option<&'a str>,
        }
        Document {
            loader_type,
            version,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ServerLoader {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Document {
            #[serde(rename = "type", deserialize_with = "nonempty_string")]
            loader_type: String,
            #[serde(default, deserialize_with = "present_value")]
            version: Option<serde_json::Value>,
        }
        let document = Document::deserialize(deserializer)?;
        match document.loader_type.as_str() {
            "vanilla" | "unrecognized" => {
                if document.version.is_some() {
                    return Err(serde::de::Error::custom(
                        "vanilla and unrecognized do not have a loader version",
                    ));
                }
                Ok(if document.loader_type == "vanilla" {
                    Self::Vanilla
                } else {
                    Self::Unrecognized
                })
            }
            other => {
                let kind: LoaderKind = other.parse().map_err(serde::de::Error::custom)?;
                let version = match document.version {
                    Some(serde_json::Value::String(version)) if is_clean_nonempty(&version) => {
                        version
                    }
                    Some(serde_json::Value::String(_)) => {
                        return Err(serde::de::Error::custom(
                            "loader version must be nonempty without leading or trailing whitespace",
                        ));
                    }
                    _ => {
                        return Err(serde::de::Error::custom(
                            "loader version must be a nonempty string",
                        ));
                    }
                };
                Ok(Self::Known { kind, version })
            }
        }
    }
}

/// The source format remains separate from the normalized runtime model.
pub(super) struct DecodedMetadata {
    pub(super) metadata: MinecraftServerMetadata,
    pub(super) source_version: u32,
    /// Original unsupported loader name dropped during legacy V1–V4 normalization.
    pub(super) dropped_unsupported_loader: Option<String>,
}

impl<'de> Deserialize<'de> for DecodedMetadata {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let source_version = value
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .and_then(|version| u32::try_from(version).ok())
            .ok_or_else(|| {
                serde::de::Error::custom("server metadata version must be an unsigned integer")
            })?;
        let mut dropped_unsupported_loader = None;
        let metadata = match source_version {
            1..=3 => {
                let legacy: v3::MinecraftServerMetadataV3 =
                    serde_json::from_value(value).map_err(serde::de::Error::custom)?;
                let loader = match legacy.loader {
                    None => ServerLoader::Unrecognized,
                    Some(loader) => normalize_legacy_loader(
                        &loader.loader_type,
                        Some(loader.version),
                        &mut dropped_unsupported_loader,
                    )
                    .map_err(serde::de::Error::custom)?,
                };
                MinecraftServerMetadata {
                    version: SERVER_METADATA_VERSION,
                    minecraft_version: legacy.minecraft_version,
                    loader,
                }
            }
            4 => {
                let legacy: v4::MinecraftServerMetadataV4 =
                    serde_json::from_value(value).map_err(serde::de::Error::custom)?;
                let loader = normalize_legacy_loader(
                    &legacy.loader.loader_type,
                    legacy.loader.version,
                    &mut dropped_unsupported_loader,
                )
                .map_err(serde::de::Error::custom)?;
                MinecraftServerMetadata {
                    version: SERVER_METADATA_VERSION,
                    minecraft_version: legacy.minecraft_version,
                    loader,
                }
            }
            SERVER_METADATA_VERSION => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Document {
                    version: u32,
                    #[serde(deserialize_with = "nonempty_string")]
                    minecraft_version: String,
                    loader: ServerLoader,
                }
                let document: Document =
                    serde_json::from_value(value).map_err(serde::de::Error::custom)?;
                MinecraftServerMetadata {
                    version: document.version,
                    minecraft_version: document.minecraft_version,
                    loader: document.loader,
                }
            }
            _ => {
                return Err(serde::de::Error::custom(format!(
                    "unsupported server metadata version {source_version}; expected 1, 2, 3, 4 or {SERVER_METADATA_VERSION}"
                )));
            }
        };
        Ok(Self {
            metadata,
            source_version,
            dropped_unsupported_loader,
        })
    }
}

fn normalize_legacy_loader(
    loader_type: &str,
    version: Option<String>,
    dropped_unsupported: &mut Option<String>,
) -> Result<ServerLoader, &'static str> {
    match loader_type {
        "vanilla" => {
            if version.is_some() {
                return Err("vanilla and unrecognized do not have a loader version");
            }
            Ok(ServerLoader::Vanilla)
        }
        "unrecognized" => {
            if version.is_some() {
                return Err("vanilla and unrecognized do not have a loader version");
            }
            Ok(ServerLoader::Unrecognized)
        }
        other => {
            let version = version
                .filter(|version| !version.trim().is_empty())
                .ok_or("loader version must be nonempty")?;
            match other.parse::<LoaderKind>() {
                Ok(kind) => Ok(ServerLoader::Known { kind, version }),
                Err(_) => {
                    *dropped_unsupported = Some(other.to_owned());
                    Ok(ServerLoader::Unrecognized)
                }
            }
        }
    }
}

pub(super) fn decode(path: &Path, bytes: &[u8]) -> Result<DecodedMetadata, MinecraftServerError> {
    serde_json::from_slice(bytes).map_err(|source| MinecraftServerError::ParseMetadata {
        path: path.to_owned(),
        source,
    })
}

/// Validates current public inputs through the same schema used for file reads.
pub(super) fn encode(
    root: &Path,
    metadata: &MinecraftServerMetadata,
) -> Result<(MinecraftServerMetadata, Vec<u8>), MinecraftServerError> {
    let bytes = serde_json::to_vec(metadata)
        .map_err(|source| MinecraftServerError::SerializeMetadata { source })?;
    let metadata = decode(
        &crate::config::layout::current().meta_path(root, "server.json"),
        &bytes,
    )?
    .metadata;
    let mut bytes = serde_json::to_vec_pretty(&metadata)
        .map_err(|source| MinecraftServerError::SerializeMetadata { source })?;
    bytes.push(b'\n');
    Ok((metadata, bytes))
}

/// Publishes only registration bytes. The caller holds the configuration lock.
pub(super) fn publish(
    root: &Path,
    bytes: &[u8],
    overwrite: bool,
) -> Result<(), MinecraftServerError> {
    let app_layout = crate::config::layout::current();
    let manifest = app_layout.meta_path(root, "server.json");
    let write = || -> std::io::Result<()> {
        let mut temporary = tempfile::NamedTempFile::new_in(app_layout.meta_dir(root))?;
        temporary.write_all(bytes)?;
        temporary.as_file().sync_all()?;
        if overwrite {
            temporary.persist(&manifest).map_err(|error| error.error)?;
        } else {
            temporary
                .persist_noclobber(&manifest)
                .map_err(|error| error.error)?;
        }
        Ok(())
    };
    write().map_err(|source| MinecraftServerError::WriteMetadata {
        path: manifest,
        source,
    })
}

fn present_value<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<serde_json::Value>, D::Error> {
    serde_json::Value::deserialize(deserializer).map(Some)
}

fn is_clean_nonempty(value: &str) -> bool {
    !value.is_empty() && value == value.trim()
}

fn nonempty_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let value = String::deserialize(deserializer)?;
    if !is_clean_nonempty(&value) {
        return Err(serde::de::Error::custom(
            "expected a nonempty string without leading or trailing whitespace",
        ));
    }
    Ok(value)
}
