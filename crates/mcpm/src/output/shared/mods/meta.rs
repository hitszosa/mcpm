//! Single source of truth for mod metadata, dependency, version-constraint, and dependency-problem
//! JSON wire specifications, stable labels, and shared Console formatters.

use kacco::operations::mods::dep_graph::{CandidateState, ProblemKind, ProblemRecord};
use kacco_lib::local::mcmod::{
    VersionConstraint, VersionOperator,
    dependency::{Dependency, DependencyKind, DependencyOrdering, DependencySide},
};

use crate::{
    display::style::{OutputStyle, text},
    output::{StableLabel, ToJson},
};

/// Stable JSON wire specifications shared across mod inspection, dependency graph, health check,
/// lifecycle, and cache metadata outputs.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Stable wire representation of a mod dependency kind.
        #[serde(rename_all = "snake_case")]
        pub(crate) enum DependencyKind {
            Required,
            Optional,
            Recommended,
            Suggested,
            Breaks,
            Conflicts,
        }

        /// Stable wire representation of a dependency side constraint.
        #[serde(rename_all = "snake_case")]
        pub(crate) enum DependencySide {
            Client,
            Server,
            Both,
        }

        /// Stable wire representation of a dependency load-ordering constraint.
        #[serde(rename_all = "snake_case")]
        pub(crate) enum DependencyOrdering {
            None,
            BeforeTarget,
            AfterTarget,
        }

        /// Stable recursive wire AST for a mod dependency version requirement.
        #[serde(tag = "type", content = "value", rename_all = "snake_case")]
        pub(crate) enum VersionConstraint {
            Any,
            Compare {
                operator: #[serde(rename_all = "snake_case")] enum {
                    Equal,
                    NotEqual,
                    Greater,
                    GreaterOrEqual,
                    Less,
                    LessOrEqual,
                },
                version: String,
            },
            Wildcard(String),
            Caret(String),
            Tilde(String),
            Recommended(String),
            All([VersionConstraint]),
            AnyOf([VersionConstraint]),
        }

        /// Stable wire representation of a declared mod dependency.
        pub(crate) struct Dependency {
            kind: DependencyKind,
            id: String,
            version_requirement: VersionConstraint,
            side: Option<DependencySide>,
            ordering: Option<DependencyOrdering>,
            reason: Option<String>,
        }

        /// Structured dependency or duplicate-primary problem record shared by `mods check` and
        /// mod lifecycle impact reports (`enable`, `disable`, `remove`).
        pub(crate) struct Problem {
            kind: #[serde(rename_all = "snake_case")] enum {
                DuplicatePrimary,
                MissingDependency,
                IncompatibleVersion,
                UnverifiedDependency,
                ConflictDetected,
                UnverifiedConflict,
            },
            loader: String,
            modid: String,
            declared_by: Option<String>,
            relation_kind: Option<DependencyKind>,
            version_requirement: Option<VersionConstraint>,
            candidate_state: #[serde(tag = "kind", rename_all = "snake_case")] enum {
                Missing,
                PrimaryDuplicates { count: usize },
                Unmatched { candidates: usize },
                Matched { candidates: usize },
                Unknown { candidates: usize },
            },
        }
    }

    impl JsonOutput for DependencyKind {}
    impl JsonOutput for DependencySide {}
    impl JsonOutput for DependencyOrdering {}
    impl JsonOutput for VersionConstraint {}
    impl JsonOutput for Dependency {}
    impl JsonOutput for Problem {}
}

impl StableLabel for DependencyKind {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Required => "required",
            Self::Optional => "optional",
            Self::Recommended => "recommended",
            Self::Suggested => "suggested",
            Self::Breaks => "breaks",
            Self::Conflicts => "conflicts",
        }
    }
}

impl StableLabel for DependencySide {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::Client => "client",
            Self::Server => "server",
            Self::Both => "both",
        }
    }
}

impl StableLabel for DependencyOrdering {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::BeforeTarget => "before_target",
            Self::AfterTarget => "after_target",
        }
    }
}

impl StableLabel for ProblemKind {
    fn stable_label(&self) -> &'static str {
        match self {
            Self::DuplicatePrimary => "duplicate_primary",
            Self::MissingDependency => "missing_dependency",
            Self::IncompatibleVersion => "incompatible_version",
            Self::UnverifiedDependency => "unverified_dependency",
            Self::ConflictDetected => "conflict_detected",
            Self::UnverifiedConflict => "unverified_conflict",
        }
    }
}

impl ToJson for DependencyKind {
    type Spec = json::DependencyKind;

    fn to_json(&self) -> Self::Spec {
        match self {
            Self::Required => json::DependencyKind::Required,
            Self::Optional => json::DependencyKind::Optional,
            Self::Recommended => json::DependencyKind::Recommended,
            Self::Suggested => json::DependencyKind::Suggested,
            Self::Breaks => json::DependencyKind::Breaks,
            Self::Conflicts => json::DependencyKind::Conflicts,
        }
    }
}

impl ToJson for DependencySide {
    type Spec = json::DependencySide;

    fn to_json(&self) -> Self::Spec {
        match self {
            Self::Client => json::DependencySide::Client,
            Self::Server => json::DependencySide::Server,
            Self::Both => json::DependencySide::Both,
        }
    }
}

impl ToJson for DependencyOrdering {
    type Spec = json::DependencyOrdering;

    fn to_json(&self) -> Self::Spec {
        match self {
            Self::None => json::DependencyOrdering::None,
            Self::BeforeTarget => json::DependencyOrdering::BeforeTarget,
            Self::AfterTarget => json::DependencyOrdering::AfterTarget,
        }
    }
}

impl ToJson for VersionConstraint {
    type Spec = json::VersionConstraint;

    fn to_json(&self) -> Self::Spec {
        use json::version_constraint::Operator;

        match self {
            Self::Any => json::VersionConstraint::Any,
            Self::Compare { operator, version } => json::VersionConstraint::Compare {
                operator: match operator {
                    VersionOperator::Equal => Operator::Equal,
                    VersionOperator::NotEqual => Operator::NotEqual,
                    VersionOperator::Greater => Operator::Greater,
                    VersionOperator::GreaterOrEqual => Operator::GreaterOrEqual,
                    VersionOperator::Less => Operator::Less,
                    VersionOperator::LessOrEqual => Operator::LessOrEqual,
                },
                version: version.clone(),
            },
            Self::Wildcard(pattern) => json::VersionConstraint::Wildcard(pattern.clone()),
            Self::Caret(version) => json::VersionConstraint::Caret(version.clone()),
            Self::Tilde(version) => json::VersionConstraint::Tilde(version.clone()),
            Self::Recommended(version) => json::VersionConstraint::Recommended(version.clone()),
            Self::All(items) => {
                json::VersionConstraint::All(items.iter().map(ToJson::to_json).collect())
            }
            Self::AnyOf(items) => {
                json::VersionConstraint::AnyOf(items.iter().map(ToJson::to_json).collect())
            }
        }
    }
}

impl ToJson for Dependency {
    type Spec = json::Dependency;

    fn to_json(&self) -> Self::Spec {
        json::Dependency {
            kind: self.kind.to_json(),
            id: self.id.clone(),
            version_requirement: self.version_requirement.to_json(),
            side: self.side.as_ref().map(ToJson::to_json),
            ordering: self.ordering.as_ref().map(ToJson::to_json),
            reason: self.reason.clone(),
        }
    }
}

impl ToJson for ProblemRecord {
    type Spec = json::Problem;

    fn to_json(&self) -> Self::Spec {
        use json::problem::{CandidateState as JsonState, Kind};

        json::Problem {
            kind: match self.kind {
                ProblemKind::DuplicatePrimary => Kind::DuplicatePrimary,
                ProblemKind::MissingDependency => Kind::MissingDependency,
                ProblemKind::IncompatibleVersion => Kind::IncompatibleVersion,
                ProblemKind::UnverifiedDependency => Kind::UnverifiedDependency,
                ProblemKind::ConflictDetected => Kind::ConflictDetected,
                ProblemKind::UnverifiedConflict => Kind::UnverifiedConflict,
            },
            loader: self.loader.clone(),
            modid: self.modid.clone(),
            declared_by: self.declared_by.clone(),
            relation_kind: self.relation_kind.as_ref().map(ToJson::to_json),
            version_requirement: self.version_requirement.as_ref().map(ToJson::to_json),
            candidate_state: match self.candidate_state {
                CandidateState::Missing => JsonState::Missing,
                CandidateState::PrimaryDuplicates { count } => {
                    JsonState::PrimaryDuplicates { count }
                }
                CandidateState::Unmatched { candidates } => JsonState::Unmatched { candidates },
                CandidateState::Matched { candidates } => JsonState::Matched { candidates },
                CandidateState::Unknown { candidates } => JsonState::Unknown { candidates },
            },
        }
    }
}

/// Formats a [`DependencyKind`] with its canonical semantic Console style.
pub(crate) fn format_kind(kind: DependencyKind, style: &OutputStyle) -> String {
    let label = kind.stable_label();
    match kind {
        DependencyKind::Required => style.important(label),
        DependencyKind::Recommended => style.secondary(label),
        DependencyKind::Suggested => style.normal(label),
        DependencyKind::Breaks => style.danger(label),
        DependencyKind::Conflicts => style.warning(label),
        DependencyKind::Optional => style.muted(label),
    }
}

/// Formats a full dependency line (`kind: id: version [rules]`) for Console output.
pub(crate) fn format_dependency(dependency: &Dependency, style: &OutputStyle) -> String {
    format!(
        "{}: {}: {}",
        format_kind(dependency.kind, style),
        style.important(text(&dependency.id)),
        format_details(dependency, style)
    )
}

/// Formats dependency version requirement plus optional `side`/`ordering`/`reason` annotations.
pub(crate) fn format_details(dependency: &Dependency, style: &OutputStyle) -> String {
    let mut value = style.important(format_version(&dependency.version_requirement));
    let mut rules = Vec::new();
    if let Some(side) = dependency.side {
        rules.push(format!("side={}", side.stable_label()));
    }
    if let Some(ordering) = dependency.ordering {
        rules.push(format!(
            "ordering={}",
            match ordering {
                DependencyOrdering::None => "none",
                DependencyOrdering::BeforeTarget => "before target",
                DependencyOrdering::AfterTarget => "after target",
            }
        ));
    }
    if let Some(reason) = &dependency.reason {
        rules.push(format!("reason={}", text(reason)));
    }
    if !rules.is_empty() {
        value.push_str(&style.muted(format!(" [{}]", rules.join("; "))));
    }
    value
}

/// Formats a [`VersionConstraint`] into a compact plain-text expression for Console and TSV.
pub(crate) fn format_version(constraint: &VersionConstraint) -> String {
    match constraint {
        VersionConstraint::Any => "*".into(),
        VersionConstraint::Compare { operator, version } => {
            let symbol = match operator {
                VersionOperator::Equal => "=",
                VersionOperator::NotEqual => "!=",
                VersionOperator::Greater => ">",
                VersionOperator::GreaterOrEqual => ">=",
                VersionOperator::Less => "<",
                VersionOperator::LessOrEqual => "<=",
            };
            format!("{symbol}{}", text(version))
        }
        VersionConstraint::Wildcard(pattern) => text(pattern),
        VersionConstraint::Caret(version) => format!("^{}", text(version)),
        VersionConstraint::Tilde(version) => format!("~{}", text(version)),
        VersionConstraint::Recommended(version) => format!("recommended({})", text(version)),
        VersionConstraint::All(conditions) => {
            join_version_group(conditions.iter().map(format_version), " && ", "*")
        }
        VersionConstraint::AnyOf(conditions) => join_version_group(
            conditions.iter().map(format_version),
            " || ",
            "<no version>",
        ),
    }
}

fn join_version_group(parts: impl Iterator<Item = String>, separator: &str, empty: &str) -> String {
    let parts: Vec<_> = parts.collect();
    match parts.len() {
        0 => empty.into(),
        1 => parts.into_iter().next().unwrap(),
        _ => format!("({})", parts.join(separator)),
    }
}
