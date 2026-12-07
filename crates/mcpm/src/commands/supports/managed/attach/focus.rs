//! Cluster attach focus target model, unified fallback focus selector (`select_next_focus`),
//! and per-instance log cursor tracking (`SeenCursors`) for zero-duplicate `@switch` replay.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use kacco::{
    operations::{
        shim::{FullStatusOutput, ShimRef, State},
        status::{ClusterGraphNode, ClusterTargetKind, GraphNodeFlag, StatusQueryOutput},
    },
    workspace::HostDomain,
};

/// Currently monitored workspace target inside an `attach` session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FocusTarget {
    /// The session's root workspace (standalone Server or Root Velocity Node).
    Root,
    /// A managed cluster child relative to the session's Root Velocity Node.
    Child {
        route_path: Vec<String>,
        server: PathBuf,
        domain: HostDomain,
    },
}

impl FocusTarget {
    pub(crate) fn is_root(&self) -> bool {
        matches!(self, Self::Root)
    }

    pub(crate) fn route_path(&self) -> Option<&[String]> {
        match self {
            Self::Root => None,
            Self::Child { route_path, .. } => Some(route_path),
        }
    }

    pub(crate) fn server_path<'a>(&'a self, root_path: &'a Path) -> &'a Path {
        match self {
            Self::Root => root_path,
            Self::Child { server, .. } => server.as_path(),
        }
    }

    pub(crate) fn domain(&self, root_domain: HostDomain) -> HostDomain {
        match self {
            Self::Root => root_domain,
            Self::Child { domain, .. } => *domain,
        }
    }

    /// Human-readable focus label used in switch dividers and notices (`"Root"` or `"@route/..."`).
    pub(crate) fn label(&self) -> String {
        match self {
            Self::Root => "Root".to_owned(),
            Self::Child { route_path, .. } => format!("@{}", route_path.join("/")),
        }
    }

    /// Optional `Status` card title label (`None` for standalone Server, `"Root"` or `"@route/..."`
    /// for Velocity cluster sessions).
    pub(crate) fn status_card_label(&self, root_domain: HostDomain) -> Option<String> {
        match (root_domain, self) {
            (HostDomain::Server, Self::Root) => None,
            (HostDomain::Node, Self::Root) => Some("Root".to_owned()),
            (_, Self::Child { .. }) => Some(self.label()),
        }
    }

    /// Returns `true` when `segments` matches this target's route path (ASCII case-insensitive).
    pub(crate) fn matches_route(&self, segments: &[String]) -> bool {
        let Self::Child { route_path, .. } = self else {
            return false;
        };
        route_path.len() == segments.len()
            && route_path
                .iter()
                .zip(segments.iter())
                .all(|(left, right)| left.eq_ignore_ascii_case(right))
    }
}

/// Resolved unclosed focus candidate returned by [`select_next_focus`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SelectedFocus {
    pub(crate) target: FocusTarget,
    pub(crate) reference: ShimRef,
}

/// Collects all open focus targets in `Root:` topology order (`Root` first if open, then every
/// open managed child in top-to-bottom DFS order, skipping `External`, `Cycle`, `Error`,
/// `Shared`, and any excluded [`ShimRef`]).
pub(crate) fn open_focus_candidates(
    status: &StatusQueryOutput,
    excluded: &[ShimRef],
) -> Vec<SelectedFocus> {
    let mut out = Vec::new();
    let root = match status {
        StatusQueryOutput::Single(single) => single,
        StatusQueryOutput::Cluster(cluster) => &cluster.root,
    };
    if let FullStatusOutput::Managed(full) = root
        && is_open_state(&full.snapshot.state)
        && !is_excluded(&full.snapshot.reference, excluded)
    {
        out.push(SelectedFocus {
            target: FocusTarget::Root,
            reference: full.snapshot.reference.clone(),
        });
    }

    if let StatusQueryOutput::Cluster(cluster) = status {
        let mut path = Vec::new();
        collect_open_children(&cluster.graph.children, excluded, &mut path, &mut out);
    }
    out
}

/// Single source of truth for picking the next open focus target from a cluster status snapshot:
///
/// 1. If `Root` is unclosed (`Running` / `Stopping` / `Killing` / `Restarting`) and not excluded -> `Root`.
/// 2. Else pick the first unclosed managed child in top-to-bottom DFS order of `ClusterStatusGraph`
///    (skipping `External`, `Cycle`, `Error`, `Shared`, and any excluded [`ShimRef`]).
/// 3. Else return `None` (all managed servers in the cluster are closed).
pub(crate) fn select_next_focus(
    status: &StatusQueryOutput,
    excluded: &[ShimRef],
) -> Option<SelectedFocus> {
    open_focus_candidates(status, excluded).into_iter().next()
}

/// Cycles to the next (`down = true`) or previous (`down = false`) open focus target in `Root:`
/// topology order, wrapping around at both ends. Returns `None` when fewer than 2 targets are open.
pub(super) fn cycle_focus(
    status: &StatusQueryOutput,
    current: &FocusTarget,
    down: bool,
) -> Option<SelectedFocus> {
    let open = open_focus_candidates(status, &[]);
    if open.len() <= 1 {
        return None;
    }
    let next_index = match open.iter().position(|candidate| &candidate.target == current) {
        Some(idx) if down => (idx + 1) % open.len(),
        Some(idx) => (idx + open.len() - 1) % open.len(),
        None if down => 0,
        None => open.len() - 1,
    };
    open.into_iter().nth(next_index)
}

fn collect_open_children(
    children: &[ClusterGraphNode],
    excluded: &[ShimRef],
    path: &mut Vec<String>,
    out: &mut Vec<SelectedFocus>,
) {
    for node in children {
        if node.target_kind == ClusterTargetKind::External
            || matches!(
                node.flag,
                GraphNodeFlag::Cycle | GraphNodeFlag::Error | GraphNodeFlag::Shared
            )
        {
            continue;
        }
        path.push(node.route.clone());
        if node.state.as_ref().is_some_and(is_open_state)
            && let (Some(domain), Some(run_id)) = (node.domain, node.run_id.as_ref())
        {
            let server = PathBuf::from(&node.target);
            let reference = ShimRef {
                server: server.clone(),
                run_id: run_id.clone(),
            };
            if !is_excluded(&reference, excluded) {
                out.push(SelectedFocus {
                    target: FocusTarget::Child {
                        route_path: path.clone(),
                        server,
                        domain,
                    },
                    reference,
                });
            }
        }
        if !node.children.is_empty() {
            collect_open_children(&node.children, excluded, path, out);
        }
        path.pop();
    }
}

fn is_open_state(state: &State) -> bool {
    !state.is_exited()
}

fn is_excluded(reference: &ShimRef, excluded: &[ShimRef]) -> bool {
    excluded.iter().any(|item| item == reference)
}

/// Strategy for opening a focus target's log stream without duplicate replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LogOpenMode {
    /// Stream all output from `cursor` with no tail truncation (fresh `launch` / `@launch`).
    FromCursor(u64),
    /// First attach visit to an already-running instance: replay up to `history_lines` lines.
    FirstVisit { history_lines: usize },
    /// Re-visiting a previously viewed `(server, run_id)`: replay only unseen bytes from
    /// `since_cursor`, bounded to the last `history_lines` logical lines.
    Resume {
        since_cursor: u64,
        history_lines: usize,
    },
}

/// Session-scoped log cursor ledger keyed by `(canonical_server_path, run_id)`.
#[derive(Debug, Default, Clone)]
pub(super) struct SeenCursors {
    seen: HashMap<(PathBuf, String), u64>,
    launched: HashMap<(PathBuf, String), u64>,
}

impl SeenCursors {
    /// Records the latest monotonic byte cursor already rendered for `reference`.
    pub(super) fn record_seen(&mut self, reference: &ShimRef, next_cursor: u64) {
        let key = (reference.server.clone(), reference.run_id.clone());
        self.launched.remove(&key);
        self.seen
            .entry(key)
            .and_modify(|existing| *existing = (*existing).max(next_cursor))
            .or_insert(next_cursor);
    }

    /// Records the `initial_cursor` of an instance started by `@launch` in this session so the
    /// first switch to it replays from boot without tail truncation.
    pub(super) fn record_launched(&mut self, reference: &ShimRef, initial_cursor: u64) {
        let key = (reference.server.clone(), reference.run_id.clone());
        if !self.seen.contains_key(&key) {
            self.launched.insert(key, initial_cursor);
        }
    }

    /// Computes the [`LogOpenMode`] for attaching or switching to `reference`.
    pub(super) fn log_open_mode(&self, reference: &ShimRef, history_lines: usize) -> LogOpenMode {
        let key = (reference.server.clone(), reference.run_id.clone());
        if let Some(&since_cursor) = self.seen.get(&key) {
            LogOpenMode::Resume {
                since_cursor,
                history_lines,
            }
        } else if let Some(&initial_cursor) = self.launched.get(&key) {
            LogOpenMode::FromCursor(initial_cursor)
        } else {
            LogOpenMode::FirstVisit { history_lines }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use kacco::operations::{
        shim::{
            CursorRange, ExitReason, FullStatusSnapshot, LaunchOrigin, NodeStage, RuntimeChannel,
            RuntimeState, ServerStage, Snapshot,
        },
        status::{ClusterStatusGraph, ClusterStatusOutput},
    };

    use super::*;

    fn root_status(state: State) -> FullStatusOutput {
        FullStatusOutput::Managed(FullStatusSnapshot {
            snapshot: Snapshot {
                reference: ShimRef {
                    server: PathBuf::from("/cluster"),
                    run_id: "root-run".to_owned(),
                },
                state,
                channel: RuntimeChannel::Node,
                logs: CursorRange {
                    oldest: 0,
                    latest: 0,
                },
                origin: LaunchOrigin::Direct,
            },
            live: None,
        })
    }

    fn child_node(
        route: &str,
        target: &str,
        domain: HostDomain,
        state: Option<State>,
        run_id: Option<&str>,
        flag: GraphNodeFlag,
        children: Vec<ClusterGraphNode>,
    ) -> ClusterGraphNode {
        ClusterGraphNode {
            parent_path: PathBuf::from("/cluster"),
            route: route.to_owned(),
            target_kind: ClusterTargetKind::Managed,
            target: target.to_owned(),
            domain: Some(domain),
            loader: Some("paper".to_owned()),
            state,
            stage: None,
            run_id: run_id.map(str::to_owned),
            pid: None,
            uptime_ms: None,
            planned_port: None,
            planned_addr: None,
            routed_addr: None,
            listening: None,
            port_policy: None,
            on_stop: None,
            spawned_by_parent: false,
            origin: None,
            flag,
            drift_detail: None,
            error: None,
            children,
        }
    }

    #[test]
    fn select_next_focus_prefers_root_then_first_open_dfs_child_and_skips_invalid_or_excluded() {
        let running_node = State::Running {
            runtime: RuntimeState::Node {
                stage: NodeStage::Done,
            },
        };
        let exited = State::Exited {
            reason: ExitReason::Exited,
        };
        let stopping_server = State::Stopping {
            runtime: RuntimeState::Server {
                stage: ServerStage::Stopping,
                rcon: kacco::operations::shim::RconStatus::Unknown,
            },
        };

        let mut external = child_node(
            "ext",
            "127.0.0.1:25565",
            HostDomain::Server,
            Some(stopping_server.clone()),
            Some("ext-run"),
            GraphNodeFlag::Ok,
            Vec::new(),
        );
        external.target_kind = ClusterTargetKind::External;

        let shared = child_node(
            "shared_alias",
            "/cluster/leaf",
            HostDomain::Server,
            Some(stopping_server.clone()),
            Some("leaf-run"),
            GraphNodeFlag::Shared,
            Vec::new(),
        );
        let leaf = child_node(
            "leaf",
            "/cluster/leaf",
            HostDomain::Server,
            Some(stopping_server.clone()),
            Some("leaf-run"),
            GraphNodeFlag::Ok,
            Vec::new(),
        );
        let sub = child_node(
            "sub",
            "/cluster/sub",
            HostDomain::Node,
            Some(exited.clone()),
            Some("sub-run"),
            GraphNodeFlag::Ok,
            vec![leaf],
        );
        let second = child_node(
            "second",
            "/cluster/second",
            HostDomain::Server,
            Some(State::Restarting {
                previous_exit: ExitReason::Crashed {
                    code: 1,
                    crash_reports: Vec::new(),
                },
                rule: "on-crash".to_owned(),
                attempt: 1,
                delay_ms: 5_000,
                remaining_ms: 3_000,
            }),
            Some("second-run"),
            GraphNodeFlag::Ok,
            Vec::new(),
        );

        let cluster = StatusQueryOutput::Cluster(ClusterStatusOutput {
            root: root_status(running_node),
            graph: ClusterStatusGraph {
                root_path: PathBuf::from("/cluster"),
                root_loader: "velocity".to_owned(),
                root_routes: BTreeMap::new(),
                children: vec![external, shared, sub, second],
                shared_targets: BTreeSet::new(),
            },
        });

        // Root open -> chooses Root.
        let picked = select_next_focus(&cluster, &[]).expect("Root should be chosen");
        assert_eq!(picked.target, FocusTarget::Root);

        // Exclude Root -> skips External, Shared, and exited sub-node, descends into sub/leaf.
        let root_ref = ShimRef {
            server: PathBuf::from("/cluster"),
            run_id: "root-run".to_owned(),
        };
        let picked_child =
            select_next_focus(&cluster, std::slice::from_ref(&root_ref)).expect("sub/leaf open");
        assert_eq!(
            picked_child.target,
            FocusTarget::Child {
                route_path: vec!["sub".to_owned(), "leaf".to_owned()],
                server: PathBuf::from("/cluster/leaf"),
                domain: HostDomain::Server,
            }
        );

        // Exclude both Root and sub/leaf -> picks Restarting `second`.
        let excluded = vec![root_ref, picked_child.reference];
        let picked_second = select_next_focus(&cluster, &excluded).expect("second open");
        assert_eq!(picked_second.target.label(), "@second");

        // Exclude all open runs -> None (exit attach).
        let mut all_excluded = excluded;
        all_excluded.push(picked_second.reference);
        assert!(select_next_focus(&cluster, &all_excluded).is_none());

        // Quick-switch cycling wraps smoothly across [Root, @sub/leaf, @second] in both directions.
        let down1 = cycle_focus(&cluster, &FocusTarget::Root, true).unwrap();
        assert_eq!(down1.target.label(), "@sub/leaf");
        let down2 = cycle_focus(&cluster, &down1.target, true).unwrap();
        assert_eq!(down2.target.label(), "@second");
        let down3 = cycle_focus(&cluster, &down2.target, true).unwrap();
        assert_eq!(down3.target, FocusTarget::Root);
        let up1 = cycle_focus(&cluster, &FocusTarget::Root, false).unwrap();
        assert_eq!(up1.target.label(), "@second");
    }

    #[test]
    fn seen_cursors_transitions_from_first_visit_or_launched_to_monotonic_resume() {
        let mut ledger = SeenCursors::default();
        let ref_a = ShimRef {
            server: PathBuf::from("/cluster/a"),
            run_id: "run-1".to_owned(),
        };
        let ref_a_restarted = ShimRef {
            server: PathBuf::from("/cluster/a"),
            run_id: "run-2".to_owned(),
        };

        assert_eq!(
            ledger.log_open_mode(&ref_a, 24),
            LogOpenMode::FirstVisit { history_lines: 24 }
        );
        ledger.record_launched(&ref_a, 0);
        assert_eq!(ledger.log_open_mode(&ref_a, 24), LogOpenMode::FromCursor(0));

        ledger.record_seen(&ref_a, 512);
        ledger.record_seen(&ref_a, 128); // monotonic max
        assert_eq!(
            ledger.log_open_mode(&ref_a, 24),
            LogOpenMode::Resume {
                since_cursor: 512,
                history_lines: 24,
            }
        );

        // New run_id after restart starts cleanly as FirstVisit.
        assert_eq!(
            ledger.log_open_mode(&ref_a_restarted, 24),
            LogOpenMode::FirstVisit { history_lines: 24 }
        );
    }
}
