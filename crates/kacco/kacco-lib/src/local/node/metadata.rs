//! Sole codec for `<meta_dir>/node.json` (version 1 Velocity node registration metadata).

use std::{io::Write, path::Path};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::NodeWorkspaceError;

/// Format version emitted for persisted local node metadata.
pub const NODE_METADATA_VERSION: u32 = 1;

/// Persisted `<meta_dir>/node.json` registration document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NodeMetadata {
    pub version: u32,
    pub node: NodeIdentity,
}

impl NodeMetadata {
    /// Constructs a v1 [`NodeMetadata`] for a declared [`NodeIdentity`].
    pub fn new(node: NodeIdentity) -> Self {
        Self {
            version: NODE_METADATA_VERSION,
            node,
        }
    }

    /// Validates this metadata document against the v1 `<meta_dir>/node.json` schema.
    pub fn validate(&self) -> Result<(), NodeWorkspaceError> {
        let bytes = serde_json::to_vec(self)
            .map_err(|source| NodeWorkspaceError::SerializeMetadata { source })?;
        let _ = decode(Path::new("node.json"), &bytes)?;
        Ok(())
    }
}

impl<'de> Deserialize<'de> for NodeMetadata {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Document {
            version: u32,
            node: NodeIdentity,
        }
        let document = Document::deserialize(deserializer)?;
        if document.version != NODE_METADATA_VERSION {
            return Err(serde::de::Error::custom(format!(
                "unsupported node metadata version {}; expected {NODE_METADATA_VERSION}",
                document.version
            )));
        }
        Ok(Self {
            version: document.version,
            node: document.node,
        })
    }
}

/// Strongly typed node proxy identity recorded in `<meta_dir>/node.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeIdentity {
    Velocity {
        version: String,
        build: Option<String>,
    },
    Unrecognized,
}

impl NodeIdentity {
    /// Canonical lowercase node type label (`"velocity"` or `"unrecognized"`).
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::Velocity { .. } => "velocity",
            Self::Unrecognized => "unrecognized",
        }
    }

    /// Returns `(version, build)` when this node is a declared Velocity proxy.
    pub fn velocity(&self) -> Option<(&str, Option<&str>)> {
        match self {
            Self::Velocity { version, build } => Some((version.as_str(), build.as_deref())),
            Self::Unrecognized => None,
        }
    }
}

impl Serialize for NodeIdentity {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (node_type, version, build) = match self {
            Self::Velocity { version, build } => {
                if !is_clean_nonempty(version) {
                    return Err(serde::ser::Error::custom(
                        "velocity version must be nonempty without leading/trailing whitespace or NUL",
                    ));
                }
                if let Some(build) = build
                    && !is_clean_nonempty(build)
                {
                    return Err(serde::ser::Error::custom(
                        "velocity build must be nonempty without leading/trailing whitespace or NUL",
                    ));
                }
                ("velocity", Some(version.as_str()), build.as_deref())
            }
            Self::Unrecognized => ("unrecognized", None, None),
        };
        #[derive(Serialize)]
        struct Document<'a> {
            #[serde(rename = "type")]
            node_type: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            version: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            build: Option<&'a str>,
        }
        Document {
            node_type,
            version,
            build,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for NodeIdentity {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Document {
            #[serde(rename = "type", deserialize_with = "clean_nonempty_string")]
            node_type: String,
            #[serde(default, deserialize_with = "present_value")]
            version: Option<serde_json::Value>,
            #[serde(default, deserialize_with = "present_value")]
            build: Option<serde_json::Value>,
        }
        let document = Document::deserialize(deserializer)?;
        match document.node_type.as_str() {
            "unrecognized" => {
                if document.version.is_some() || document.build.is_some() {
                    return Err(serde::de::Error::custom(
                        "unrecognized node must not specify version or build",
                    ));
                }
                Ok(Self::Unrecognized)
            }
            "velocity" => {
                let version = match document.version {
                    Some(serde_json::Value::String(version)) if is_clean_nonempty(&version) => {
                        version
                    }
                    Some(serde_json::Value::String(_)) => {
                        return Err(serde::de::Error::custom(
                            "velocity version must be nonempty without leading/trailing whitespace or NUL",
                        ));
                    }
                    _ => {
                        return Err(serde::de::Error::custom(
                            "velocity version must be a nonempty string",
                        ));
                    }
                };
                let build = match document.build {
                    None => None,
                    Some(serde_json::Value::String(build)) if is_clean_nonempty(&build) => {
                        Some(build)
                    }
                    Some(serde_json::Value::String(_)) => {
                        return Err(serde::de::Error::custom(
                            "velocity build must be nonempty without leading/trailing whitespace or NUL",
                        ));
                    }
                    Some(_) => {
                        return Err(serde::de::Error::custom(
                            "velocity build must be a nonempty string when present",
                        ));
                    }
                };
                Ok(Self::Velocity { version, build })
            }
            other => Err(serde::de::Error::custom(format!(
                "unknown node type {other:?}; expected \"velocity\" or \"unrecognized\""
            ))),
        }
    }
}

pub(crate) fn decode(path: &Path, bytes: &[u8]) -> Result<NodeMetadata, NodeWorkspaceError> {
    serde_json::from_slice(bytes).map_err(|source| NodeWorkspaceError::ParseMetadata {
        path: path.to_owned(),
        source,
    })
}

/// Validates public inputs through the same schema used for file reads and formats pretty JSON.
pub(crate) fn encode(
    root: &Path,
    metadata: &NodeMetadata,
) -> Result<(NodeMetadata, Vec<u8>), NodeWorkspaceError> {
    let bytes = serde_json::to_vec(metadata)
        .map_err(|source| NodeWorkspaceError::SerializeMetadata { source })?;
    let validated = decode(
        &crate::config::layout::current().meta_path(root, "node.json"),
        &bytes,
    )?;
    let mut pretty = serde_json::to_vec_pretty(&validated)
        .map_err(|source| NodeWorkspaceError::SerializeMetadata { source })?;
    pretty.push(b'\n');
    Ok((validated, pretty))
}

/// Atomically publishes `<meta_dir>/node.json` while the caller holds the workspace write lock.
pub(crate) fn publish(
    root: &Path,
    bytes: &[u8],
    overwrite: bool,
) -> Result<(), NodeWorkspaceError> {
    let app_layout = crate::config::layout::current();
    let manifest = app_layout.meta_path(root, "node.json");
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
    write().map_err(|source| NodeWorkspaceError::WriteMetadata {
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
    !value.is_empty() && value == value.trim() && !value.contains('\0')
}

fn clean_nonempty_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let value = String::deserialize(deserializer)?;
    if !is_clean_nonempty(&value) {
        return Err(serde::de::Error::custom(
            "expected a nonempty string without leading/trailing whitespace or NUL",
        ));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_metadata_codec_round_trips_and_rejects_malformed_documents() {
        let root = tempfile::tempdir().unwrap();

        let with_build = NodeMetadata::new(NodeIdentity::Velocity {
            version: "4.3.1".into(),
            build: Some("45".into()),
        });
        let (validated, bytes) = encode(root.path(), &with_build).unwrap();
        assert_eq!(validated, with_build);
        assert_eq!(decode(root.path(), &bytes).unwrap(), with_build);
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "version": 1,
                "node": { "type": "velocity", "version": "4.3.1", "build": "45" }
            })
        );

        // Omitted build must serialize without a "build" key.
        let without_build = NodeMetadata::new(NodeIdentity::Velocity {
            version: "4.3.1".into(),
            build: None,
        });
        let (_, bytes) = encode(root.path(), &without_build).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(json["node"].get("build").is_none());
        assert_eq!(decode(root.path(), &bytes).unwrap(), without_build);

        // Unrecognized node has neither version nor build.
        let unrecognized = NodeMetadata::new(NodeIdentity::Unrecognized);
        let (_, bytes) = encode(root.path(), &unrecognized).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            serde_json::json!({ "version": 1, "node": { "type": "unrecognized" } })
        );
        assert_eq!(decode(root.path(), &bytes).unwrap(), unrecognized);

        // Reject unsupported versions, unknown fields, unknown types, whitespace/NUL, and extra fields on unrecognized.
        for bad in [
            r#"{"version": 2, "node": {"type": "unrecognized"}}"#,
            r#"{"version": 1, "node": {"type": "unrecognized"}, "extra": true}"#,
            r#"{"version": 1, "node": {"type": "bungeecord", "version": "1.0"}}"#,
            r#"{"version": 1, "node": {"type": "unrecognized", "version": "4.3.1"}}"#,
            r#"{"version": 1, "node": {"type": "unrecognized", "build": null}}"#,
            r#"{"version": 1, "node": {"type": "velocity"}}"#,
            r#"{"version": 1, "node": {"type": "velocity", "version": " 4.3.1"}}"#,
            r#"{"version": 1, "node": {"type": "velocity", "version": "4.3.1", "build": ""}}"#,
            r#"{"version": 1, "node": {"type": "velocity", "version": "4.3.1", "build": null}}"#,
            r#"{"version": 1, "node": {"type": "velocity", "version": "4.3.1\u0000"}}"#,
            r#"{"version": 1, "node": {"type": "velocity", "version": "4.3.1", "extra": 1}}"#,
        ] {
            assert!(
                decode(root.path(), bad.as_bytes()).is_err(),
                "expected invalid node.json to fail: {bad}"
            );
        }
    }
}
