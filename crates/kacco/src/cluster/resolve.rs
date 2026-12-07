//! `@route[/subroute...]` cluster child selector parsing and Host-side topology resolution.
//!
//! Enforces that every ancestor Velocity node along the route chain is registered, declares
//! `[cluster]`, and is currently `State::Running` before returning the canonical target path
//! and its direct cluster parent reference.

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
use crate::{
    operations::shim::{FullStatusInput, FullStatusOutput, State},
    shim,
    workspace::{self, HostDomain, Kind},
};

/// Direct parent Velocity node and matched route key identifying a cluster child.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClusterChildRef {
    pub parent: PathBuf,
    pub route: String,
}

/// Host-resolved target workspace path together with its direct cluster parent reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedClusterChild {
    pub target: PathBuf,
    pub parent: PathBuf,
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
    if !raw.starts_with('@') {
        return Ok(None);
    }
    let segments = parse_selector_segments(raw)?;
    Ok(Some(ClusterSelector {
        raw: raw.to_owned(),
        segments,
    }))
}

/// Resolves `segments` under `root` on the owning Host, checking that every parent Velocity node
/// along the chain is registered, configures `[cluster]`, and is currently `State::Running`.
pub(crate) async fn resolve_child(
    root: PathBuf,
    raw: String,
    segments: Vec<String>,
) -> Result<ResolvedClusterChild> {
    if segments.is_empty()
        || segments.iter().any(|segment| {
            segment.is_empty()
                || segment.contains('/')
                || segment.contains('\\')
                || segment.contains('\0')
                || segment.chars().any(char::is_whitespace)
        })
    {
        return Err(attach_selector_tip(
            ClusterResolveError::InvalidSelector { raw: raw.clone() },
            &raw,
        ));
    }

    let root_canonical = std::fs::canonicalize(&root)
        .with_context(|| format!("failed to resolve cluster root workspace {}", root.display()))?;

    let mut current = root_canonical;
    let mut current_label = root.display().to_string();
    let mut ancestors = vec![current.clone()];
    let mut direct_parent = PathBuf::new();
    let mut matched_route = String::new();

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

        ensure_parent_running(&current, &current_label, &raw).await?;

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
                current = child_canonical;
                ancestors.push(current.clone());
                current_label = format!("@{}", segments[..=index].join("/"));
            }
        }
    }

    if matches!(workspace::kind(&current), Ok(Kind::Remote)) {
        return Err(workspace::WorkspaceError::RemoteTargetNotLocal {
            path: current,
            expected: None,
        }
        .into());
    }

    Ok(ResolvedClusterChild {
        target: current,
        parent: direct_parent,
        route: matched_route,
    })
}

async fn ensure_parent_running(parent: &Path, parent_label: &str, target_raw: &str) -> Result<()> {
    let status = shim::full_status(FullStatusInput {
        server: parent.to_path_buf(),
        expected_domain: Some(HostDomain::Node),
    })
    .await?;
    match status {
        FullStatusOutput::Managed(full)
            if matches!(full.snapshot.state, State::Running { .. }) && full.live.is_some() =>
        {
            Ok(())
        }
        FullStatusOutput::Managed(full) => Err(ClusterResolveError::ParentNotRunning {
            parent: parent_label.to_owned(),
            state: full.snapshot.state.label().to_ascii_lowercase(),
            target: target_raw.to_owned(),
        }
        .into()),
        FullStatusOutput::NoManagedRun { .. } => Err(ClusterResolveError::ParentNotRunning {
            parent: parent_label.to_owned(),
            state: "stopped (no managed run)".to_owned(),
            target: target_raw.to_owned(),
        }
        .into()),
    }
}

fn parse_selector_segments(raw: &str) -> Result<Vec<String>> {
    let body = raw
        .strip_prefix('@')
        .expect("caller checked leading '@' prefix");
    if body.is_empty()
        || body.contains('\\')
        || body.contains('\0')
        || body.chars().any(char::is_whitespace)
    {
        return Err(attach_selector_tip(
            ClusterResolveError::InvalidSelector {
                raw: raw.to_owned(),
            },
            raw,
        ));
    }
    let segments: Vec<String> = body.split('/').map(str::to_owned).collect();
    if segments.iter().any(String::is_empty) {
        return Err(attach_selector_tip(
            ClusterResolveError::InvalidSelector {
                raw: raw.to_owned(),
            },
            raw,
        ));
    }
    Ok(segments)
}

fn attach_selector_tip(error: ClusterResolveError, raw: &str) -> anyhow::Error {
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
    #[error(
        "parent node {parent:?} is not running (current state: {state}); cluster child {target:?} can only be operated while its parent node is running"
    )]
    ParentNotRunning {
        parent: String,
        state: String,
        target: String,
    },
    #[error("cluster route {parent:?} is a Minecraft Server, not a Velocity node, so it has no child {child:?}")]
    IntermediateNotNode { parent: String, child: String },
    #[error("cluster route {route:?} points to external server {address:?} and is not a managed workspace")]
    ExternalChild { route: String, address: String },
    #[error("cluster cycle detected while resolving route {route:?} to {path:?}")]
    Cycle { route: String, path: PathBuf },
}
