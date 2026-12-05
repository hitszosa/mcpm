//! Single-source-of-truth dependency problem detection shared by `check`, `view --problem`, and
//! mod-change impact analysis.

use super::matching;
use kacco_lib::local::mcmod::{
    VersionConstraint, VersionOperator,
    dependency::{DependencyKind, DependencyMatch, graph::DependencyGraph},
};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Pure structured category of a detected dependency graph problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemKind {
    DuplicatePrimary,
    MissingDependency,
    IncompatibleVersion,
    UnverifiedDependency,
    ConflictDetected,
    UnverifiedConflict,
}

/// Candidate availability and evaluation summary for a problem record.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CandidateState {
    Missing,
    PrimaryDuplicates { count: usize },
    Unmatched { candidates: usize },
    Matched { candidates: usize },
    Unknown { candidates: usize },
}

/// Pure structured problem entry derived directly from a [`DependencyGraph`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemRecord {
    pub kind: ProblemKind,
    pub loader: String,
    pub modid: String,
    pub declared_by: Option<String>,
    pub relation_kind: Option<DependencyKind>,
    pub version_requirement: Option<VersionConstraint>,
    pub candidate_state: CandidateState,
}

/// Canonical problem predicate shared by [`collect_problems`] and [`super::Rule::problem`].
pub(crate) fn is_problem_edge(kind: DependencyKind, state: DependencyMatch) -> bool {
    match kind {
        DependencyKind::Required => {
            matches!(state, DependencyMatch::Unmatched | DependencyMatch::Unknown)
        }
        DependencyKind::Breaks | DependencyKind::Conflicts => {
            matches!(state, DependencyMatch::Matched | DependencyMatch::Unknown)
        }
        DependencyKind::Optional | DependencyKind::Recommended | DependencyKind::Suggested => false,
    }
}

/// Collects all duplicate-primary node problems and failing dependency/conflict edges in
/// deterministic order.
pub(crate) fn collect_problems(graph: &DependencyGraph) -> Vec<ProblemRecord> {
    let mut records = Vec::new();
    for node in graph.nodes() {
        let identifier = node.identifier();
        if let Some(count) = node.duplicate_primary_count() {
            records.push(ProblemRecord {
                kind: ProblemKind::DuplicatePrimary,
                loader: identifier.loader().as_str().to_owned(),
                modid: identifier.id().to_owned(),
                declared_by: None,
                relation_kind: None,
                version_requirement: None,
                candidate_state: CandidateState::PrimaryDuplicates { count },
            });
        }
        for candidate in node.candidates() {
            let source = candidate.identifier();
            for (target, dependency) in candidate.outgoing() {
                let state = matching::target(graph, target, dependency);
                if !is_problem_edge(dependency.kind, state) {
                    continue;
                }
                let target_candidates = graph
                    .node(target)
                    .map_or(0, |target_node| target_node.candidates().len());
                let (kind, candidate_state) =
                    classify_edge_problem(dependency.kind, state, target_candidates);
                records.push(ProblemRecord {
                    kind,
                    loader: target.loader().as_str().to_owned(),
                    modid: target.id().to_owned(),
                    declared_by: Some(source.id().to_owned()),
                    relation_kind: Some(dependency.kind),
                    version_requirement: Some(dependency.version_requirement.clone()),
                    candidate_state,
                });
            }
        }
    }
    records.sort_by(|left, right| {
        (
            left.loader.as_str(),
            left.modid.as_str(),
            left.kind,
            left.declared_by.as_deref(),
            left.relation_kind.map(relation_order),
        )
            .cmp(&(
                right.loader.as_str(),
                right.modid.as_str(),
                right.kind,
                right.declared_by.as_deref(),
                right.relation_kind.map(relation_order),
            ))
            .then_with(|| {
                cmp_opt_version_constraint(
                    left.version_requirement.as_ref(),
                    right.version_requirement.as_ref(),
                )
            })
            .then_with(|| left.candidate_state.cmp(&right.candidate_state))
    });
    records
}

fn classify_edge_problem(
    relation: DependencyKind,
    state: DependencyMatch,
    target_candidates: usize,
) -> (ProblemKind, CandidateState) {
    match (relation, state) {
        (DependencyKind::Required, DependencyMatch::Unmatched) if target_candidates == 0 => {
            (ProblemKind::MissingDependency, CandidateState::Missing)
        }
        (DependencyKind::Required, DependencyMatch::Unmatched) => (
            ProblemKind::IncompatibleVersion,
            CandidateState::Unmatched {
                candidates: target_candidates,
            },
        ),
        (DependencyKind::Required, DependencyMatch::Unknown) => (
            ProblemKind::UnverifiedDependency,
            CandidateState::Unknown {
                candidates: target_candidates,
            },
        ),
        (DependencyKind::Breaks | DependencyKind::Conflicts, DependencyMatch::Matched) => (
            ProblemKind::ConflictDetected,
            CandidateState::Matched {
                candidates: target_candidates,
            },
        ),
        (DependencyKind::Breaks | DependencyKind::Conflicts, DependencyMatch::Unknown) => (
            ProblemKind::UnverifiedConflict,
            CandidateState::Unknown {
                candidates: target_candidates,
            },
        ),
        _ => unreachable!("classify_edge_problem called only when is_problem_edge is true"),
    }
}

pub(super) fn relation_order(kind: DependencyKind) -> usize {
    match kind {
        DependencyKind::Required => 0,
        DependencyKind::Optional => 1,
        DependencyKind::Recommended => 2,
        DependencyKind::Suggested => 3,
        DependencyKind::Breaks => 4,
        DependencyKind::Conflicts => 5,
    }
}

fn cmp_opt_version_constraint(
    left: Option<&VersionConstraint>,
    right: Option<&VersionConstraint>,
) -> Ordering {
    match (left, right) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(left), Some(right)) => cmp_version_constraint(left, right),
    }
}

fn cmp_version_constraint(left: &VersionConstraint, right: &VersionConstraint) -> Ordering {
    use VersionConstraint::*;
    let rank = |constraint: &VersionConstraint| -> u8 {
        match constraint {
            Any => 0,
            Compare { .. } => 1,
            Wildcard(_) => 2,
            Caret(_) => 3,
            Tilde(_) => 4,
            Recommended(_) => 5,
            All(_) => 6,
            AnyOf(_) => 7,
        }
    };
    let op_rank = |op: VersionOperator| -> u8 {
        match op {
            VersionOperator::Equal => 0,
            VersionOperator::NotEqual => 1,
            VersionOperator::Greater => 2,
            VersionOperator::GreaterOrEqual => 3,
            VersionOperator::Less => 4,
            VersionOperator::LessOrEqual => 5,
        }
    };
    rank(left).cmp(&rank(right)).then_with(|| match (left, right) {
        (Any, Any) => Ordering::Equal,
        (
            Compare {
                operator: lo,
                version: lv,
            },
            Compare {
                operator: ro,
                version: rv,
            },
        ) => op_rank(*lo).cmp(&op_rank(*ro)).then_with(|| lv.cmp(rv)),
        (Wildcard(l), Wildcard(r))
        | (Caret(l), Caret(r))
        | (Tilde(l), Tilde(r))
        | (Recommended(l), Recommended(r)) => l.cmp(r),
        (All(l), All(r)) | (AnyOf(l), AnyOf(r)) => {
            for (li, ri) in l.iter().zip(r.iter()) {
                let ord = cmp_version_constraint(li, ri);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            l.len().cmp(&r.len())
        }
        _ => unreachable!("same rank guarantees matching variants"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::mods::dep_graph::{FilterInput, ViewInput, view};
    use kacco_lib::local::mcmod::{
        ModInfo, ModMeta, VersionOperator,
        dependency::{
            Dependency,
            graph::{candidate::ExternalCandidate, identifier::DependencyIdentifier},
        },
    };
    use kacco_lib::local::modloader::ModLoaderKind;

    fn dep(kind: DependencyKind, id: &str, version_requirement: VersionConstraint) -> Dependency {
        Dependency {
            kind,
            id: id.into(),
            version_requirement,
            side: None,
            ordering: None,
            reason: None,
        }
    }

    fn mod_meta(loader: &str, id: &str, version: &str, dependencies: Vec<Dependency>) -> ModMeta {
        ModMeta {
            loader: loader.parse().unwrap(),
            mods: vec![ModInfo {
                name: id.into(),
                modid: id.into(),
                version: version.into(),
                dependencies,
            }],
            nested: Vec::new(),
        }
    }

    fn problem_view_empty(graph: &DependencyGraph) -> bool {
        view::build(
            graph,
            ViewInput {
                filter: FilterInput {
                    problem: true,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap()
        .trees
        .is_empty()
    }

    #[test]
    fn healthy_graph_and_non_problem_relations_produce_zero_issues_and_empty_problem_tree() {
        let mut graph = DependencyGraph::new();
        graph.add_modfile(&mod_meta(
            "fabric",
            "app",
            "1.0.0",
            vec![
                dep(
                    DependencyKind::Required,
                    "lib",
                    VersionConstraint::Compare {
                        operator: VersionOperator::GreaterOrEqual,
                        version: "1.0.0".into(),
                    },
                ),
                dep(DependencyKind::Optional, "absent_opt", VersionConstraint::Any),
                dep(
                    DependencyKind::Recommended,
                    "absent_rec",
                    VersionConstraint::Any,
                ),
                dep(
                    DependencyKind::Suggested,
                    "absent_sug",
                    VersionConstraint::Any,
                ),
                dep(
                    DependencyKind::Breaks,
                    "lib",
                    VersionConstraint::Compare {
                        operator: VersionOperator::Less,
                        version: "1.0.0".into(),
                    },
                ),
                dep(
                    DependencyKind::Conflicts,
                    "absent_conflict",
                    VersionConstraint::Any,
                ),
            ],
        ));
        graph.add_modfile(&mod_meta("fabric", "lib", "1.2.0", vec![]));

        assert!(collect_problems(&graph).is_empty());
        assert!(problem_view_empty(&graph));
    }

    #[test]
    fn classifies_all_problem_categories_and_matches_problem_view_parity() {
        let mut graph = DependencyGraph::new();
        // Missing required dependency
        graph.add_modfile(&mod_meta(
            "fabric",
            "needs_missing",
            "1.0.0",
            vec![dep(
                DependencyKind::Required,
                "absent_dep",
                VersionConstraint::Any,
            )],
        ));
        // Incompatible version on present required dependency
        graph.add_modfile(&mod_meta(
            "fabric",
            "needs_newer",
            "1.0.0",
            vec![dep(
                DependencyKind::Required,
                "old_lib",
                VersionConstraint::Compare {
                    operator: VersionOperator::GreaterOrEqual,
                    version: "2.0.0".into(),
                },
            )],
        ));
        graph.add_modfile(&mod_meta("fabric", "old_lib", "1.0.0", vec![]));
        // Unverified required dependency (empty candidate version yields Unknown in Fabric)
        graph.add_modfile(&mod_meta(
            "fabric",
            "needs_unverified",
            "1.0.0",
            vec![dep(
                DependencyKind::Required,
                "weird_lib",
                VersionConstraint::Compare {
                    operator: VersionOperator::GreaterOrEqual,
                    version: "1.0.0".into(),
                },
            )],
        ));
        graph.add_modfile(&mod_meta("fabric", "weird_lib", "", vec![]));
        // Breaks matched + Conflicts unknown
        graph.add_modfile(&mod_meta(
            "fabric",
            "breaker",
            "1.0.0",
            vec![
                dep(DependencyKind::Breaks, "old_lib", VersionConstraint::Any),
                dep(
                    DependencyKind::Conflicts,
                    "weird_lib",
                    VersionConstraint::Compare {
                        operator: VersionOperator::GreaterOrEqual,
                        version: "1.0.0".into(),
                    },
                ),
            ],
        ));
        // Duplicate primary
        graph.add_modfile(&mod_meta("fabric", "dup", "1.0.0", vec![]));
        graph.add_modfile(&mod_meta("fabric", "dup", "2.0.0", vec![]));

        let issues = collect_problems(&graph);
        assert!(!problem_view_empty(&graph));
        assert_eq!(issues.len(), 6);

        assert!(issues.iter().any(|issue| {
            issue.kind == ProblemKind::MissingDependency
                && issue.modid == "absent_dep"
                && issue.declared_by.as_deref() == Some("needs_missing")
                && issue.relation_kind == Some(DependencyKind::Required)
                && issue.candidate_state == CandidateState::Missing
        }));
        assert!(issues.iter().any(|issue| {
            issue.kind == ProblemKind::IncompatibleVersion
                && issue.modid == "old_lib"
                && issue.declared_by.as_deref() == Some("needs_newer")
                && issue.relation_kind == Some(DependencyKind::Required)
                && issue.candidate_state == CandidateState::Unmatched { candidates: 1 }
        }));
        assert!(issues.iter().any(|issue| {
            issue.kind == ProblemKind::UnverifiedDependency
                && issue.modid == "weird_lib"
                && issue.declared_by.as_deref() == Some("needs_unverified")
                && issue.relation_kind == Some(DependencyKind::Required)
                && issue.candidate_state == CandidateState::Unknown { candidates: 1 }
        }));
        assert!(issues.iter().any(|issue| {
            issue.kind == ProblemKind::ConflictDetected
                && issue.modid == "old_lib"
                && issue.declared_by.as_deref() == Some("breaker")
                && issue.relation_kind == Some(DependencyKind::Breaks)
                && issue.candidate_state == CandidateState::Matched { candidates: 1 }
        }));
        assert!(issues.iter().any(|issue| {
            issue.kind == ProblemKind::UnverifiedConflict
                && issue.modid == "weird_lib"
                && issue.declared_by.as_deref() == Some("breaker")
                && issue.relation_kind == Some(DependencyKind::Conflicts)
                && issue.candidate_state == CandidateState::Unknown { candidates: 1 }
        }));
        assert!(issues.iter().any(|issue| {
            issue.kind == ProblemKind::DuplicatePrimary
                && issue.modid == "dup"
                && issue.declared_by.is_none()
                && issue.relation_kind.is_none()
                && issue.version_requirement.is_none()
                && issue.candidate_state == CandidateState::PrimaryDuplicates { count: 2 }
        }));
    }

    #[test]
    fn external_candidate_resolves_required_minecraft_problem_in_both_issues_and_problem_tree() {
        let mut graph = DependencyGraph::new();
        graph.add_modfile(&mod_meta(
            "fabric",
            "app",
            "1.0.0",
            vec![dep(
                DependencyKind::Required,
                "minecraft",
                VersionConstraint::Compare {
                    operator: VersionOperator::Equal,
                    version: "1.21.1".into(),
                },
            )],
        ));
        assert_eq!(collect_problems(&graph).len(), 1);
        assert!(!problem_view_empty(&graph));

        graph.add_external(ExternalCandidate {
            identifier: DependencyIdentifier::from_parts(ModLoaderKind::Fabric, "minecraft".into()),
            version: Some("1.21.1".into()),
        });
        assert!(collect_problems(&graph).is_empty());
        assert!(problem_view_empty(&graph));
    }
}
