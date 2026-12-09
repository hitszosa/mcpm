//! CLI `<loader>[:<version>]` specification parsers: `InstallerSpec` for `add-loader`
//! (`forge|fabric|neoforge`) and `NewLoaderSpec` for `server new` (all 7 host loaders).

use std::str::FromStr;

use anyhow::Result;
use kacco::operations::server::{
    loader::LoaderRequest,
    new::{CoreRequest, NewTarget},
};
use kacco_lib::download::{core::CoreKind, loader::InstallerKind};

use crate::output::UsageError;

/// Parsed `<forge|fabric|neoforge>[:<version>]` CLI argument for `server add-loader`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InstallerSpec {
    pub family: InstallerKind,
    pub version: Option<String>,
}

impl InstallerSpec {
    /// Merges an optional inline `:version` with an explicit `--loader-version`,
    /// rejecting conflicting dual declarations.
    pub(super) fn into_request(self, explicit_version: Option<String>) -> Result<LoaderRequest> {
        let version = merge_version(self.family.as_str(), self.version, explicit_version)?;
        Ok(LoaderRequest {
            family: self.family,
            version,
        })
    }
}

impl FromStr for InstallerSpec {
    type Err = String;

    fn from_str(input: &str) -> std::result::Result<Self, Self::Err> {
        let (raw_name, raw_version) = split_spec(input);
        let normalized = raw_name.trim().to_ascii_lowercase();
        let family = match normalized.as_str() {
            "forge" => InstallerKind::Forge,
            "fabric" => InstallerKind::Fabric,
            "neoforge" => InstallerKind::NeoForge,
            other if other.parse::<CoreKind>().is_ok() => {
                return Err(format!(
                    "{other:?} is a standalone server core and cannot be added onto an existing Vanilla server; create a new server with `new --loader {other}` instead"
                ));
            }
            other => {
                return Err(format!(
                    "unsupported mod loader {other:?}; expected forge, fabric, or neoforge (optionally followed by :<version>)"
                ));
            }
        };
        let version = parse_inline_version(family.as_str(), raw_version)?;
        Ok(Self { family, version })
    }
}

/// Parsed `<forge|fabric|neoforge|paper|purpur|folia|leaves>[:<version>]` CLI argument for `server new`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NewLoaderSpec {
    kind: NewLoaderKind,
    version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NewLoaderKind {
    Installer(InstallerKind),
    Core(CoreKind),
}

impl NewLoaderKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Installer(family) => family.as_str(),
            Self::Core(core) => core.as_str(),
        }
    }
}

impl NewLoaderSpec {
    /// Merges an optional inline `:version` with `--loader-version` into a mutually exclusive [`NewTarget`].
    pub(super) fn into_target(self, explicit_version: Option<String>) -> Result<NewTarget> {
        let version = merge_version(self.kind.as_str(), self.version, explicit_version)?;
        Ok(match self.kind {
            NewLoaderKind::Installer(family) => NewTarget::Vanilla {
                loader: Some(LoaderRequest { family, version }),
            },
            NewLoaderKind::Core(core) => NewTarget::Core(CoreRequest { core, version }),
        })
    }
}

impl FromStr for NewLoaderSpec {
    type Err = String;

    fn from_str(input: &str) -> std::result::Result<Self, Self::Err> {
        let (raw_name, raw_version) = split_spec(input);
        let normalized = raw_name.trim().to_ascii_lowercase();
        let kind = match normalized.as_str() {
            "forge" => NewLoaderKind::Installer(InstallerKind::Forge),
            "fabric" => NewLoaderKind::Installer(InstallerKind::Fabric),
            "neoforge" => NewLoaderKind::Installer(InstallerKind::NeoForge),
            other => match other.parse::<CoreKind>() {
                Ok(core) => NewLoaderKind::Core(core),
                Err(_) => {
                    return Err(format!(
                        "unsupported loader {other:?}; expected forge, fabric, neoforge, paper, purpur, folia, or leaves (optionally followed by :<version>)"
                    ));
                }
            },
        };
        let version = parse_inline_version(kind.as_str(), raw_version)?;
        Ok(Self { kind, version })
    }
}

fn split_spec(input: &str) -> (&str, Option<&str>) {
    match input.split_once(':') {
        Some((name, version)) => (name, Some(version)),
        None => (input, None),
    }
}

fn parse_inline_version(name: &str, raw_version: Option<&str>) -> std::result::Result<Option<String>, String> {
    match raw_version {
        Some(version) => {
            let trimmed = version.trim();
            if trimmed.is_empty() {
                return Err(format!("loader version after '{name}:' cannot be empty"));
            }
            Ok(Some(trimmed.to_owned()))
        }
        None => Ok(None),
    }
}

fn merge_version(
    name: &str,
    inline: Option<String>,
    explicit: Option<String>,
) -> Result<Option<String>> {
    match (inline, explicit) {
        (Some(_), Some(_)) => Err(UsageError::InvalidArgument(format!(
            "loader version specified both inline ({name}:<version>) and via --loader-version; specify it only once"
        ))
        .into()),
        (Some(version), None) => Ok(Some(version)),
        (None, Some(version)) => {
            let trimmed = version.trim();
            if trimmed.is_empty() {
                return Err(UsageError::InvalidArgument(
                    "--loader-version cannot be empty".to_owned(),
                )
                .into());
            }
            Ok(Some(trimmed.to_owned()))
        }
        (None, None) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installer_spec_accepts_only_mod_loaders_and_rejects_server_cores() {
        let plain: InstallerSpec = "neoforge".parse().unwrap();
        assert_eq!(
            plain.clone().into_request(None).unwrap(),
            LoaderRequest {
                family: InstallerKind::NeoForge,
                version: None,
            }
        );
        assert_eq!(
            plain.into_request(Some("21.1.72".into())).unwrap(),
            LoaderRequest {
                family: InstallerKind::NeoForge,
                version: Some("21.1.72".into()),
            }
        );

        let inline: InstallerSpec = "forge:1.20.4-49.2.0".parse().unwrap();
        assert_eq!(
            inline.clone().into_request(None).unwrap(),
            LoaderRequest {
                family: InstallerKind::Forge,
                version: Some("1.20.4-49.2.0".into()),
            }
        );
        assert!(inline.into_request(Some("49.2.0".into())).is_err());

        assert!("fabric:".parse::<InstallerSpec>().is_err());
        assert!("quilt:0.1.0".parse::<InstallerSpec>().is_err());
        for core in ["paper", "purpur:2345", "folia", "leaves"] {
            assert!(core.parse::<InstallerSpec>().is_err(), "{core}");
        }
    }

    #[test]
    fn new_loader_spec_routes_mod_loaders_and_server_cores_to_mutually_exclusive_targets() {
        let fabric: NewLoaderSpec = "fabric:0.16.10".parse().unwrap();
        assert_eq!(
            fabric.clone().into_target(None).unwrap(),
            NewTarget::Vanilla {
                loader: Some(LoaderRequest {
                    family: InstallerKind::Fabric,
                    version: Some("0.16.10".into()),
                }),
            }
        );
        assert!(fabric.into_target(Some("0.16.10".into())).is_err());

        let paper: NewLoaderSpec = "paper".parse().unwrap();
        assert_eq!(
            paper.into_target(Some("212".into())).unwrap(),
            NewTarget::Core(CoreRequest {
                core: CoreKind::Paper,
                version: Some("212".into()),
            })
        );

        let leaves: NewLoaderSpec = "leaves:82".parse().unwrap();
        assert_eq!(
            leaves.into_target(None).unwrap(),
            NewTarget::Core(CoreRequest {
                core: CoreKind::Leaves,
                version: Some("82".into()),
            })
        );

        assert!("purpur:".parse::<NewLoaderSpec>().is_err());
        assert!("velocity".parse::<NewLoaderSpec>().is_err());
    }
}
