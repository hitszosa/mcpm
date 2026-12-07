//! `@route[/subroute...]` cluster child selector parsing and Host-side static topology resolution.
//!
//! Traverses registered current-version `Kind::Node` workspaces declaring `[cluster]` along the
//! route chain without requiring ancestor Velocity nodes to be running, returning the canonical
//! cluster root, canonical route path, validated target domain, and direct parent reference.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use kacco_exec::error::TippedError;
use kacco_lib::local::{
    managed::journal::WorkspaceLock,
    node::config::{self as node_config, ClusterServerEntry, NodeOverrides},
};
use kacco_rich::rich;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::launch::resolve_child_path;
use crate::workspace::{self, HostDomain, Kind};

/// Direct parent Velocity node and matched route key identifying a cluster child.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClusterChildRef {
    pub parent: PathBuf,
    pub route: String,
}

/// Host-resolved target workspace together with its cluster root, canonical route path,
/// validated domain, and direct parent reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedClusterChild {
    /// Canonical cluster root Velocity node path where resolution started.
    pub root: PathBuf,
    /// Canonical matched route keys from `root` to `target` (e.g. `["sub", "leaf"]`).
    pub route_path: Vec<String>,
    /// Canonical target child workspace path.
    pub target: PathBuf,
    /// Resolved and schema-validated domain of `target` (`Server` or `Node`).
    pub domain: HostDomain,
    /// Direct parent Velocity node canonical path.
    pub parent: PathBuf,
    /// Canonical route key in the direct parent's `[cluster.servers]`.
    pub route: String,
}

impl ResolvedClusterChild {
    /// Extracts the direct parent/route reference passed to cluster-aware launch.
    pub fn child_ref(&self) -> ClusterChildRef {
        ClusterChildRef {
            parent: self.parent.clone(),
            route: self.route.clone(),
        }
    }
}

/// Parsed `@route[/subroute...]` selector recognized from a CLI path argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClusterSelector {
    /// Original argument starting with `@` (retained for diagnostics and `./@name` tips).
    pub raw: String,
    /// Non-empty route segments split by `/`.
    pub segments: Vec<String>,
}

/// Parses a `route[/subroute...]` cluster route path (without a leading `@`) into non-empty
/// segments.
///
/// Shared single source of truth used by both [`parse_child_selector`] (after stripping `@`)
/// and interactive `attach` subserver commands.
pub fn parse_route_segments(raw: &str) -> Result<Vec<String>> {
    if raw.is_empty() {
        return Err(ClusterResolveError::InvalidSelector {
            raw: raw.to_owned(),
        }
        .into());
    }
    let segments: Vec<String> = raw.split('/').map(str::to_owned).collect();
    if segments
        .iter()
        .any(|segment| !is_valid_route_segment(segment))
    {
        return Err(ClusterResolveError::InvalidSelector {
            raw: raw.to_owned(),
        }
        .into());
    }
    Ok(segments)
}

/// Parses a leading-`@` path into a [`ClusterSelector`]; returns `Ok(None)` for ordinary paths.
///
/// Any literal starting with `@` is always interpreted as a cluster child selector and never
/// falls back to the local filesystem. Local directories starting with `@` must be addressed
/// with an explicit path prefix such as `./@server`.
pub fn parse_child_selector(path: &Path) -> Result<Option<ClusterSelector>> {
    let Some(raw) = path.to_str() else {
        if path.as_os_str().as_encoded_bytes().starts_with(b"@") {
            let display = path.display().to_string();
            return Err(attach_selector_tip(
                ClusterResolveError::InvalidSelector {
                    raw: display.clone(),
                },
                &display,
            ));
        }
        return Ok(None);
    };
    let Some(body) = raw.strip_prefix('@') else {
        return Ok(None);
    };
    let segments = parse_route_segments(body).map_err(|_| {
        attach_selector_tip(
            ClusterResolveError::InvalidSelector {
                raw: raw.to_owned(),
            },
            raw,
        )
    })?;
    Ok(Some(ClusterSelector {
        raw: raw.to_owned(),
        segments,
    }))
}

/// Resolves `segments` under `root` on the owning Host using static `[cluster.servers]` topology.
///
/// Validates that every ancestor along the route chain is a registered current-version Velocity
/// node declaring `[cluster]`, matches routes case-insensitively to canonical keys, rejects
/// external routes, cycles, and `Kind::Remote` workspaces, and schema-validates the resolved
/// target domain. Does not require ancestor Velocity nodes to be running.
pub(crate) async fn resolve_child(
    root: PathBuf,
    raw: String,
    segments: Vec<String>,
) -> Result<ResolvedClusterChild> {
    if segments.is_empty()
        || segments
            .iter()
            .any(|segment| !is_valid_route_segment(segment))
    {
        return Err(attach_selector_tip(
            ClusterResolveError::InvalidSelector { raw: raw.clone() },
            &raw,
        ));
    }

    let root_canonical = std::fs::canonicalize(&root)
        .with_context(|| format!("failed to resolve cluster root workspace {}", root.display()))?;

    let mut current = root_canonical.clone();
    let mut current_label = root.display().to_string();
    let mut ancestors = vec![current.clone()];
    let mut direct_parent = PathBuf::new();
    let mut matched_route = String::new();
    let mut route_path = Vec::with_capacity(segments.len());

    for (index, segment) in segments.iter().enumerate() {
        match workspace::kind(&current) {
            Ok(Kind::Node) => {}
            Ok(Kind::Server) if index == 0 => {
                return Err(attach_selector_tip(
                    ClusterResolveError::RootNotClusterNode {
                        root: current_label,
                        raw: raw.clone(),
                    },
                    &raw,
                ));
            }
            Ok(Kind::Server) => {
                return Err(ClusterResolveError::IntermediateNotNode {
                    parent: current_label,
                    child: segment.clone(),
                }
                .into());
            }
            Ok(Kind::Remote) => {
                return Err(workspace::WorkspaceError::RemoteTargetNotLocal {
                    path: current,
                    expected: Some(HostDomain::Node),
                }
                .into());
            }
            Err(error) => return Err(error),
        }

        workspace::require_current_node(&current)?;

        let read_root = current.clone();
        let cluster = tokio::task::spawn_blocking(move || {
            if !node_config::configuration_files(&read_root)?.node_toml {
                return Ok(None);
            }
            let lock = WorkspaceLock::acquire_read(&read_root)?;
            let snapshot =
                node_config::read_snapshot_locked(&read_root, &lock, &NodeOverrides::default())?;
            Ok::<_, anyhow::Error>(snapshot.config.cluster)
        })
        .await
        .context("cluster configuration read task panicked")??;

        let Some(cluster) = cluster else {
            let error = ClusterResolveError::NoClusterConfigured {
                parent: current_label,
                raw: raw.clone(),
            };
            return Err(if index == 0 {
                attach_selector_tip(error, &raw)
            } else {
                error.into()
            });
        };

        let Some((route_key, entry)) = cluster
            .servers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(segment))
        else {
            let available: Vec<&str> = cluster.servers.keys().map(String::as_str).collect();
            return Err(attach_selector_tip(
                ClusterResolveError::ChildNotFound {
                    segment: segment.clone(),
                    parent: current_label,
                    available: format_available_routes(&available),
                },
                &raw,
            ));
        };

        match entry {
            ClusterServerEntry::External(external) => {
                return Err(ClusterResolveError::ExternalChild {
                    route: route_key.clone(),
                    address: external.address.clone(),
                }
                .into());
            }
            ClusterServerEntry::Managed(managed) => {
                let child_raw = resolve_child_path(&current, &managed.path);
                let child_canonical = std::fs::canonicalize(&child_raw).with_context(|| {
                    format!(
                        "failed to resolve cluster child {:?} path {}",
                        route_key,
                        child_raw.display()
                    )
                })?;
                if ancestors.contains(&child_canonical) {
                    return Err(ClusterResolveError::Cycle {
                        route: route_key.clone(),
                        path: child_canonical,
                    }
                    .into());
                }
                direct_parent = current;
                matched_route = route_key.clone();
                route_path.push(route_key.clone());
                current = child_canonical;
                ancestors.push(current.clone());
                current_label = format!("@{}", route_path.join("/"));
            }
        }
    }

    let domain = workspace::resolve_host_domain(&current, None)?;
    workspace::require_current_for_domain(&current, domain)?;

    Ok(ResolvedClusterChild {
        root: root_canonical,
        route_path,
        target: current,
        domain,
        parent: direct_parent,
        route: matched_route,
    })
}

fn is_valid_route_segment(segment: &str) -> bool {
    !segment.is_empty()
        && !segment.contains('/')
        && !segment.contains('\\')
        && !segment.contains('\0')
        && !segment.chars().any(char::is_whitespace)
}

fn attach_selector_tip(error: ClusterResolveError, raw: &str) -> anyhow::Error {
    if !raw.starts_with('@') {
        return error.into();
    }
    let local_escape = if raw == "@" || raw.contains('/') || raw.contains('\\') {
        "./@server".to_owned()
    } else {
        format!("./{raw}")
    };
    let tip = rich!(
        "Use `@path/to/subnode` to select a child node in the cluster (for example `@subnode1/server4`).\n\
         Use `{local_escape}` to target a local server directory whose name starts with `@`."
    );
    TippedError::new(error, Some(tip.clone()), Some(tip)).into()
}

fn format_available_routes(routes: &[&str]) -> String {
    if routes.is_empty() {
        "no routes declared".to_owned()
    } else {
        format!("available routes: {}", routes.join(", "))
    }
}

/// Errors produced while parsing or resolving `@route[/subroute...]` cluster selectors.
#[derive(Debug, Error)]
pub(crate) enum ClusterResolveError {
    #[error("invalid cluster child selector {raw:?}")]
    InvalidSelector { raw: String },
    #[error("workspace {root:?} is not a registered Velocity node; cannot resolve cluster child {raw:?}")]
    RootNotClusterNode { root: String, raw: String },
    #[error("node {parent:?} has no [cluster] configuration; cannot resolve cluster child {raw:?}")]
    NoClusterConfigured { parent: String, raw: String },
    #[error("cluster child {segment:?} was not found under {parent:?} ({available})")]
    ChildNotFound {
        segment: String,
        parent: String,
        available: String,
    },
    #[error("cluster route {parent:?} is a Minecraft Server, not a Velocity node, so it has no child {child:?}")]
    IntermediateNotNode { parent: String, child: String },
    #[error("cluster route {route:?} points to external server {address:?} and is not a managed workspace")]
    ExternalChild { route: String, address: String },
    #[error("cluster cycle detected while resolving route {route:?} to {path:?}")]
    Cycle { route: String, path: PathBuf },
}
