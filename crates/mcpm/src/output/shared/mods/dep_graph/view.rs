//! Unified output contract for `mods dep-graph view` (`Console` and `JSON`) and shared
//! Console dependency-tree rendering reused by `mods check`.

use std::io::{self, Write};

use kacco::operations::mods::dep_graph::{
    CandidateSummary, CandidateView, Fold, MatchState, TreeEntry, TreeLabel, ViewOutput,
};
use kacco_lib::local::mcmod::dependency::DependencyKind;
use kacco_rich::Role;

use crate::{
    display::style::{OutputStyle, text},
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
    theme,
};

use super::{
    super::meta::{format_details, format_kind},
    mod_identifier_to_json,
};

/// Supported output modes for `mods dep-graph view` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified output model for `mods dep-graph view` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) view: &'a ViewOutput,
}

/// Stable JSON wire specifications for `mods dep-graph view --json` (recursive `children` trees).
pub(crate) mod json {
    use crate::output::{json::JsonOutput, shared::mods::meta};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mods dep-graph view --json`.
        pub(crate) struct View {
            reverse: bool,
            identification_failures: usize,
            trees: [TreeItem],
        }

        /// Concrete candidate variant shared between single-candidate nodes and expanded candidate items.
        #[serde(tag = "kind", rename_all = "snake_case")]
        pub(crate) enum CandidateView {
            External { version: Option<String> },
            Primary { version: String },
            Nested { version: String },
        }

        /// Recursive dependency tree entry (`kind = "node" | "candidate"`).
        #[serde(tag = "kind", rename_all = "snake_case")]
        pub(crate) enum TreeItem {
            Node {
                identifier: super::super::json::ModIdentifier,
                root: bool,
                candidates: #[serde(tag = "kind", rename_all = "snake_case")] enum {
                    Missing,
                    One { candidate: CandidateView },
                    Multiple { count: usize },
                },
                duplicate_primary: Option<usize>,
                relation: Option<meta::json::Dependency>,
                state: Option<String>,
                folded: Option<#[serde(rename_all = "snake_case")] enum {
                    Cycle,
                    Shared,
                }>,
                children: [TreeItem],
            },
            Candidate {
                candidate: CandidateView,
                relation: Option<meta::json::Dependency>,
                state: Option<String>,
                children: [TreeItem],
            },
        }
    }

    impl JsonOutput for View {}
}

impl ToJson for Output<'_> {
    type Spec = json::View;

    fn to_json(&self) -> Self::Spec {
        json::View {
            reverse: self.view.reverse,
            identification_failures: self.view.identification_failures,
            trees: self
                .view
                .trees
                .iter()
                .filter_map(|entries| reconstruct_tree(entries))
                .collect(),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        write_graph(self.view, true, out, mode)?;
        Ok(())
    }
}

/// Renders filtered dependency trees for Console (`Interactive` or `Plain`) and returns the number
/// of rendered trees.
///
/// When `identification_failures > 0`, emits the incomplete-identification banner at most once at
/// the very top. `show_incomplete_when_empty` controls whether the banner still appears when
/// `view.trees` is empty (`true` for `dep-graph view`; `false` for `mods check`, which renders its
/// own dedicated status line when no problem trees exist).
pub(crate) fn write_graph(
    view: &ViewOutput,
    show_incomplete_when_empty: bool,
    out: &mut impl Write,
    mode: ConsoleMode,
) -> io::Result<usize> {
    let style = mode.style();
    if view.identification_failures > 0 && (!view.trees.is_empty() || show_incomplete_when_empty) {
        writeln!(
            out,
            "{}",
            style.warning(format!(
                "Identification: incomplete ({} failed loader attempts)",
                view.identification_failures
            ))
        )?;
    }
    let mut ancestors = Vec::new();
    for (tree_index, tree) in view.trees.iter().enumerate() {
        if tree_index > 0 {
            writeln!(out)?;
        }
        for entry in tree {
            if let Some(parent) = entry.parent {
                ancestors.clear();
                let mut ancestor = &tree[parent];
                while let Some(parent) = ancestor.parent {
                    ancestors.push(ancestor.last);
                    ancestor = &tree[parent];
                }
                for &last in ancestors.iter().rev() {
                    write!(
                        out,
                        "{}",
                        style.muted(if last { "     " } else { "│    " })
                    )?;
                }
                write!(
                    out,
                    "{}",
                    style.muted(if entry.last {
                        "└─── "
                    } else {
                        "├─── "
                    })
                )?;
            }
            writeln!(out, "{}", render_label(&entry.label, &style, view.reverse))?;
        }
    }
    Ok(view.trees.len())
}

/// Reconstructs a nested recursive [`json::TreeItem`] from a flat pre-order [`TreeEntry`] slice
/// in O(N) time without deep recursion.
pub(crate) fn reconstruct_tree(entries: &[TreeEntry]) -> Option<json::TreeItem> {
    if entries.is_empty() {
        return None;
    }
    let mut children_slots: Vec<Vec<json::TreeItem>> =
        (0..entries.len()).map(|_| Vec::new()).collect();
    let mut root = None;
    for (index, entry) in entries.iter().enumerate().rev() {
        let mut children = std::mem::take(&mut children_slots[index]);
        children.reverse();
        let item = tree_item_from_backend(&entry.label, children);
        match entry.parent {
            Some(parent) => children_slots[parent].push(item),
            None => root = Some(item),
        }
    }
    root
}

fn tree_item_from_backend(label: &TreeLabel, children: Vec<json::TreeItem>) -> json::TreeItem {
    use json::tree_item::{Candidates, Folded};

    match label {
        TreeLabel::Node {
            identifier,
            root,
            candidates,
            duplicate_primary,
            relation,
            state,
            folded,
        } => json::TreeItem::Node {
            identifier: mod_identifier_to_json(identifier),
            root: *root,
            candidates: match candidates {
                CandidateSummary::Missing => Candidates::Missing,
                CandidateSummary::One(candidate) => Candidates::One {
                    candidate: candidate_view_to_json(candidate),
                },
                CandidateSummary::Multiple(count) => Candidates::Multiple { count: *count },
            },
            duplicate_primary: *duplicate_primary,
            relation: relation.as_ref().map(ToJson::to_json),
            state: state.map(|state| match_state_label(state).to_owned()),
            folded: folded.as_ref().map(|fold| match fold {
                Fold::Cycle => Folded::Cycle,
                Fold::Shared => Folded::Shared,
            }),
            children,
        },
        TreeLabel::Candidate {
            candidate,
            relation,
            state,
        } => json::TreeItem::Candidate {
            candidate: candidate_view_to_json(candidate),
            relation: relation.as_ref().map(ToJson::to_json),
            state: state.map(|state| match_state_label(state).to_owned()),
            children,
        },
    }
}

fn candidate_view_to_json(candidate: &CandidateView) -> json::CandidateView {
    match candidate {
        CandidateView::External { version } => json::CandidateView::External {
            version: version.clone(),
        },
        CandidateView::Primary { version } => json::CandidateView::Primary {
            version: version.clone(),
        },
        CandidateView::Nested { version } => json::CandidateView::Nested {
            version: version.clone(),
        },
    }
}

fn match_state_label(state: MatchState) -> &'static str {
    match state {
        MatchState::Matched => "matched",
        MatchState::Unmatched => "unmatched",
        MatchState::Unknown => "unknown",
    }
}

fn render_label(entry: &TreeLabel, style: &OutputStyle, reverse: bool) -> String {
    match entry {
        TreeLabel::Candidate {
            candidate,
            relation,
            state,
        } => candidate_label(
            candidate,
            relation.as_ref().zip(*state).map(|(d, s)| (d.kind, s)),
            style,
        ),
        TreeLabel::Node {
            identifier,
            root,
            candidates,
            duplicate_primary,
            relation,
            state,
            folded,
        } => {
            let prefix = if *root {
                style.loader(
                    &identifier.loader,
                    &format!("{}:", text(&identifier.loader)),
                )
            } else {
                String::new()
            };
            let mut value = format!("[{prefix}{}]", style.important(text(&identifier.id)));
            let state = relation
                .as_ref()
                .zip(*state)
                .map(|(dependency, state)| (dependency.kind, state));
            match candidates {
                CandidateSummary::Missing => value.push_str(&style.warning(" [no candidate]")),
                CandidateSummary::One(candidate) => {
                    value.push_str(&candidate_suffix(candidate, state, style))
                }
                CandidateSummary::Multiple(count) => {
                    value.push_str(&style.normal(format!(" [{count} candidates]")))
                }
            }
            if let Some(count) = duplicate_primary {
                value.push_str(&style.danger(format!(" [duplicate primary: {count}]")));
            }
            if let Some(dependency) = relation {
                value = if reverse {
                    format!(
                        "({} by){value} {}{}{}",
                        format_kind(dependency.kind, style),
                        style.muted("(parent: "),
                        format_details(dependency, style),
                        style.muted(")")
                    )
                } else {
                    format!(
                        "({}){value} {}",
                        format_kind(dependency.kind, style),
                        format_details(dependency, style)
                    )
                };
            }
            if let Some(folded) = folded {
                match folded {
                    Fold::Cycle => value.push_str(&style.warning(" [cycle]")),
                    Fold::Shared => value.push_str(&style.muted(" [shared]")),
                }
            }
            value
        }
    }
}

fn candidate_suffix(
    candidate: &CandidateView,
    state: Option<(DependencyKind, MatchState)>,
    style: &OutputStyle,
) -> String {
    let value = match candidate {
        CandidateView::External { version } => version.as_ref().map_or_else(
            || " [external]".to_owned(),
            |version| format!("@{} [external]", text(version)),
        ),
        CandidateView::Primary { version } => format!("@{}", text(version)),
        CandidateView::Nested { version } => format!("@{} [nested]", text(version)),
    };
    paint_candidate(value, state, style)
}

fn candidate_label(
    candidate: &CandidateView,
    state: Option<(DependencyKind, MatchState)>,
    style: &OutputStyle,
) -> String {
    let value = match candidate {
        CandidateView::External { version } => version.as_ref().map_or_else(
            || "[external]".to_owned(),
            |version| format!("[external @{}]", text(version)),
        ),
        CandidateView::Primary { version } => format!("[primary @{}]", text(version)),
        CandidateView::Nested { version } => format!("[nested @{}]", text(version)),
    };
    paint_candidate(value, state, style)
}

fn paint_candidate(
    mut value: String,
    state: Option<(DependencyKind, MatchState)>,
    style: &OutputStyle,
) -> String {
    if !style.colored() {
        if let Some((_, match_state)) = state {
            let tag = match match_state {
                MatchState::Matched => " [matched]",
                MatchState::Unmatched => " [unmatched]",
                MatchState::Unknown => " [unknown]",
            };
            value.push_str(tag);
        }
        return value;
    }
    let paint = match state {
        None => theme::console(Role::Normal),
        Some((_, MatchState::Unknown)) => theme::console(Role::Warning),
        Some((kind, state)) => {
            let incompatible = matches!(kind, DependencyKind::Breaks | DependencyKind::Conflicts);
            if (state == MatchState::Matched) != incompatible {
                theme::console(Role::Success)
            } else {
                theme::console(Role::Danger)
            }
        }
    };
    style.paint(value, paint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kacco::operations::mods::dep_graph::Identifier;
    use kacco_lib::local::mcmod::{VersionConstraint, VersionOperator, dependency::Dependency};

    fn dep(id: &str, constraint: VersionConstraint) -> Dependency {
        Dependency {
            kind: DependencyKind::Required,
            id: id.to_owned(),
            version_requirement: constraint,
            side: None,
            ordering: None,
            reason: None,
        }
    }

    #[test]
    fn reconstruct_tree_and_plain_console_preserve_hierarchy_and_match_states() {
        assert!(reconstruct_tree(&[]).is_none());

        let entries = vec![
            TreeEntry {
                parent: None,
                last: true,
                label: TreeLabel::Node {
                    identifier: Identifier {
                        loader: "fabric".into(),
                        id: "iris".into(),
                    },
                    root: true,
                    candidates: CandidateSummary::One(CandidateView::Primary {
                        version: "1.8.0".into(),
                    }),
                    duplicate_primary: None,
                    relation: None,
                    state: None,
                    folded: None,
                },
            },
            TreeEntry {
                parent: Some(0),
                last: false,
                label: TreeLabel::Node {
                    identifier: Identifier {
                        loader: "fabric".into(),
                        id: "sodium".into(),
                    },
                    root: false,
                    candidates: CandidateSummary::Missing,
                    duplicate_primary: None,
                    relation: Some(dep(
                        "sodium",
                        VersionConstraint::Compare {
                            operator: VersionOperator::GreaterOrEqual,
                            version: "0.6.0".into(),
                        },
                    )),
                    state: Some(MatchState::Unmatched),
                    folded: None,
                },
            },
            TreeEntry {
                parent: Some(0),
                last: true,
                label: TreeLabel::Node {
                    identifier: Identifier {
                        loader: "fabric".into(),
                        id: "cloth-config".into(),
                    },
                    root: false,
                    candidates: CandidateSummary::Multiple(2),
                    duplicate_primary: None,
                    relation: Some(dep("cloth-config", VersionConstraint::Any)),
                    state: Some(MatchState::Matched),
                    folded: None,
                },
            },
            TreeEntry {
                parent: Some(2),
                last: false,
                label: TreeLabel::Candidate {
                    candidate: CandidateView::Primary {
                        version: "15.0.140".into(),
                    },
                    relation: Some(dep("cloth-config", VersionConstraint::Any)),
                    state: Some(MatchState::Matched),
                },
            },
            TreeEntry {
                parent: Some(2),
                last: true,
                label: TreeLabel::Candidate {
                    candidate: CandidateView::External { version: None },
                    relation: Some(dep("cloth-config", VersionConstraint::Any)),
                    state: Some(MatchState::Unknown),
                },
            },
        ];

        let view = ViewOutput {
            reverse: false,
            identification_failures: 1,
            trees: vec![entries],
        };

        // Verify nested JSON structure with explicit nulls and snake_case tags.
        let spec = Output { view: &view }.to_json();
        let value = serde_json::to_value(&spec).unwrap();
        assert_eq!(value["reverse"], false);
        assert_eq!(value["identification_failures"], 1);
        let root = &value["trees"][0];
        assert_eq!(root["kind"], "node");
        assert_eq!(root["identifier"]["loader"], "fabric");
        assert_eq!(root["identifier"]["id"], "iris");
        assert_eq!(root["candidates"]["kind"], "one");
        assert_eq!(root["candidates"]["candidate"]["kind"], "primary");
        assert_eq!(root["duplicate_primary"], serde_json::Value::Null);
        assert_eq!(root["folded"], serde_json::Value::Null);
        let children = root["children"].as_array().unwrap();
        assert_eq!(children.len(), 2);
        assert_eq!(children[0]["candidates"]["kind"], "missing");
        assert_eq!(
            children[0]["relation"]["version_requirement"]["type"],
            "compare"
        );
        assert_eq!(
            children[0]["relation"]["version_requirement"]["value"]["operator"],
            "greater_or_equal"
        );
        let grand = children[1]["children"].as_array().unwrap();
        assert_eq!(grand.len(), 2);
        assert_eq!(grand[0]["kind"], "candidate");
        assert_eq!(grand[0]["state"], "matched");
        assert_eq!(grand[1]["candidate"]["kind"], "external");
        assert_eq!(grand[1]["candidate"]["version"], serde_json::Value::Null);
        assert_eq!(grand[1]["state"], "unknown");

        // Verify Plain console output preserves match tags and emits incomplete banner once.
        let mut plain = Vec::new();
        Output { view: &view }
            .to_console(&mut plain, ConsoleMode::Plain)
            .unwrap();
        let rendered = String::from_utf8(plain).unwrap();
        assert_eq!(rendered.matches("Identification: incomplete").count(), 1);
        assert!(rendered.contains("├─── (required)[sodium] [no candidate] >=0.6.0"));
        assert!(rendered.contains("     ├─── [primary @15.0.140] [matched]"));
        assert!(rendered.contains("     └─── [external] [unknown]"));
    }
}
