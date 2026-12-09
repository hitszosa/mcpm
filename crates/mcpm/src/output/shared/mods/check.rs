//! Unified output contract for `mods check` (`Console`, `TSV`, and `JSON`).

use std::io::{self, Write};

use clap::ValueEnum;
use kacco::operations::mods::dep_graph::{BuildOutput, CandidateState};
use kacco_rich::rich;

use crate::{
    display::{rich::line, style::OutputStyle},
    output::{
        ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson, ToTsv, TsvColumn,
        tsv::{write_columns_header, write_columns_row},
    },
};

use super::{dep_graph::view, meta::format_version};

/// Supported output modes for `mods check` (`Console` on TTY, `TSV` on non-TTY).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Selectable TSV columns for `mods check`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum CheckColumn {
    IssueKind,
    Loader,
    Modid,
    DeclaredBy,
    RelationKind,
    VersionReq,
    CandidateState,
}

impl CheckColumn {
    pub(crate) const DEFAULTS: &'static [Self] = Self::ALL;
}

impl TsvColumn for CheckColumn {
    const ALL: &'static [Self] = &[
        Self::IssueKind,
        Self::Loader,
        Self::Modid,
        Self::DeclaredBy,
        Self::RelationKind,
        Self::VersionReq,
        Self::CandidateState,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::IssueKind => "issue_kind",
            Self::Loader => "loader",
            Self::Modid => "modid",
            Self::DeclaredBy => "declared_by",
            Self::RelationKind => "relation_kind",
            Self::VersionReq => "version_req",
            Self::CandidateState => "candidate_state",
        }
    }
}

/// Unified output model for `mods check` (`Console`, `TSV`, and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) graph: &'a BuildOutput,
    pub(crate) allow_incomplete: bool,
}

/// Stable JSON wire specifications for `mods check --json`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, shared::mods::meta};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mods check --json`.
        pub(crate) struct Check {
            passed: bool,
            allow_incomplete: bool,
            identification_failures: usize,
            issues: [meta::json::Problem],
        }
    }

    impl JsonOutput for Check {}
}

impl ToJson for Output<'_> {
    type Spec = json::Check;

    fn to_json(&self) -> Self::Spec {
        let passed = self.graph.issues.is_empty()
            && (self.graph.identification_failures == 0 || self.allow_incomplete);
        json::Check {
            passed,
            allow_incomplete: self.allow_incomplete,
            identification_failures: self.graph.identification_failures,
            issues: self.graph.issues.iter().map(ToJson::to_json).collect(),
        }
    }
}

impl ToTsv for Output<'_> {
    type Column = CheckColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        write_columns_header(out, headers, columns)?;
        for issue in &self.graph.issues {
            let version_req = issue
                .version_requirement
                .as_ref()
                .map(format_version)
                .unwrap_or_default();
            let state = candidate_state_tsv(&issue.candidate_state);
            write_columns_row(out, columns, |column| match column {
                CheckColumn::IssueKind => issue.kind.stable_label(),
                CheckColumn::Loader => issue.loader.as_str(),
                CheckColumn::Modid => issue.modid.as_str(),
                CheckColumn::DeclaredBy => issue.declared_by.as_deref().unwrap_or(""),
                CheckColumn::RelationKind => issue
                    .relation_kind
                    .as_ref()
                    .map(StableLabel::stable_label)
                    .unwrap_or(""),
                CheckColumn::VersionReq => version_req.as_str(),
                CheckColumn::CandidateState => state.as_str(),
            })?;
        }
        Ok(())
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        if view::write_graph(&self.graph.problems, false, out, mode)? == 0 {
            let style = mode.style();
            let message = if self.graph.identification_failures == 0 {
                rich!("[Check passed. No problems found.](success)")
            } else if self.allow_incomplete {
                rich!(
                    "[Check passed with warnings. Some mod files could not be identified.](warning)"
                )
            } else {
                rich!("[Check incomplete. Some mod files could not be identified.](warning)")
            };
            writeln!(out, "{}", line(&message, &style))?;
        }
        Ok(())
    }
}

/// Writes a concise non-zero failure summary to `stderr` for non-JSON modes without polluting
/// `stdout`.
pub(crate) fn write_failure_summary(
    issue_count: usize,
    identification_failures: usize,
    allow_incomplete: bool,
    stderr: &mut impl Write,
) -> io::Result<()> {
    let style = OutputStyle::stderr();
    let incomplete = identification_failures > 0 && !allow_incomplete;
    let message = match (issue_count > 0, incomplete) {
        (true, true) => rich!(
            "[Check failed:](danger) {issue_count} problem(s) and {identification_failures} identification failure(s)."
        ),
        (true, false) if identification_failures > 0 => rich!(
            "[Check failed:](danger) {issue_count} problem(s) ({identification_failures} identification failure(s) ignored)."
        ),
        (true, false) => rich!("[Check failed:](danger) {issue_count} problem(s) found."),
        (false, true) => rich!(
            "[Check failed:](danger) {identification_failures} identification failure(s) (pass `--allow-incomplete` to ignore)."
        ),
        (false, false) => return Ok(()),
    };
    writeln!(stderr, "{}", line(&message, &style))?;
    stderr.flush()
}

fn candidate_state_tsv(state: &CandidateState) -> String {
    match state {
        CandidateState::Missing => "missing".to_owned(),
        CandidateState::PrimaryDuplicates { count } => format!("duplicate_primary:{count}"),
        CandidateState::Unmatched { candidates } => format!("unmatched:{candidates}"),
        CandidateState::Matched { candidates } => format!("matched:{candidates}"),
        CandidateState::Unknown { candidates } => format!("unknown:{candidates}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kacco::operations::mods::dep_graph::{ProblemKind, ProblemRecord, ViewOutput};
    use kacco_lib::local::mcmod::{VersionConstraint, VersionOperator, dependency::DependencyKind};

    #[test]
    fn check_json_omits_issue_count_and_preserves_nulls_and_tagged_states() {
        let graph = BuildOutput {
            snapshot: Vec::new(),
            view: None,
            problems: ViewOutput {
                reverse: false,
                identification_failures: 0,
                trees: Vec::new(),
            },
            issues: vec![
                ProblemRecord {
                    kind: ProblemKind::DuplicatePrimary,
                    loader: "fabric".into(),
                    modid: "isolated".into(),
                    declared_by: None,
                    relation_kind: None,
                    version_requirement: None,
                    candidate_state: CandidateState::PrimaryDuplicates { count: 2 },
                },
                ProblemRecord {
                    kind: ProblemKind::MissingDependency,
                    loader: "fabric".into(),
                    modid: "sodium".into(),
                    declared_by: Some("iris".into()),
                    relation_kind: Some(DependencyKind::Required),
                    version_requirement: Some(VersionConstraint::Compare {
                        operator: VersionOperator::GreaterOrEqual,
                        version: "0.6.0".into(),
                    }),
                    candidate_state: CandidateState::Missing,
                },
            ],
            identification_failures: 0,
        };

        let spec = Output {
            graph: &graph,
            allow_incomplete: false,
        }
        .to_json();
        let value = serde_json::to_value(&spec).unwrap();
        assert_eq!(value["passed"], false);
        assert_eq!(value["allow_incomplete"], false);
        assert_eq!(value["identification_failures"], 0);
        assert!(value.get("issue_count").is_none());

        let dup = &value["issues"][0];
        assert_eq!(dup["kind"], "duplicate_primary");
        assert_eq!(dup["declared_by"], serde_json::Value::Null);
        assert_eq!(dup["relation_kind"], serde_json::Value::Null);
        assert_eq!(dup["version_requirement"], serde_json::Value::Null);
        assert_eq!(dup["candidate_state"]["kind"], "primary_duplicates");
        assert_eq!(dup["candidate_state"]["count"], 2);

        let missing = &value["issues"][1];
        assert_eq!(missing["kind"], "missing_dependency");
        assert_eq!(missing["declared_by"], "iris");
        assert_eq!(missing["relation_kind"], "required");
        assert_eq!(missing["version_requirement"]["type"], "compare");
        assert_eq!(
            missing["version_requirement"]["value"]["operator"],
            "greater_or_equal"
        );
        assert_eq!(missing["candidate_state"]["kind"], "missing");
    }
}
