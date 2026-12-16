//! Owned operation inputs, graph results and terminal-independent tree models.

use super::super::loading::ScopeInput;
use super::{problems::ProblemRecord, view::filter::FilterInput};
use anyhow::Result;
use kacco_exec::error::PortableError;
use kacco_lib::local::mcmod::dependency::graph::identifier::DependencyIdentifier;
use kacco_lib::local::mcmod::dependency::{Dependency, DependencyMatch};
use kacco_lib::local::modloader::ModLoaderKind;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identifier {
    pub loader: String,
    pub id: String,
}
impl Identifier {
    pub(crate) fn try_into_runtime(self) -> Result<DependencyIdentifier> {
        let loader: ModLoaderKind = self.loader.parse()?;
        Ok(DependencyIdentifier::from_parts(loader, self.id))
    }
}
impl From<&DependencyIdentifier> for Identifier {
    fn from(value: &DependencyIdentifier) -> Self {
        Self {
            loader: value.loader().as_str().to_owned(),
            id: value.id().to_owned(),
        }
    }
}
#[derive(Debug, Serialize, Deserialize)]
pub struct ExternalInput {
    pub identifier: Identifier,
    pub version: Option<String>,
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BuildInput {
    pub scope: ScopeInput,
    pub external: Vec<ExternalInput>,
    #[serde(default)]
    pub include_disabled: bool,
    /// `None` resolves to Host `backend/runtime.toml` `[execution].parallelism`.
    #[serde(default)]
    pub parallelism: Option<usize>,
    /// Optional live view projection computed on the Host from the built graph.
    #[serde(default)]
    pub view: Option<ViewInput>,
    /// Whether to serialize the graph storage JSON snapshot into `BuildOutput::snapshot`.
    #[serde(default = "default_true")]
    pub include_snapshot: bool,
    /// Whether to build the default problem tree into `BuildOutput::problems`.
    #[serde(default = "default_true")]
    pub include_problems: bool,
}
#[derive(Debug, Serialize, Deserialize)]
pub enum BuildEvent {
    Progress { completed: usize, total: usize },
    Diagnostic(PortableError),
    Finished(BuildOutput),
}
#[derive(Debug, Serialize, Deserialize)]
pub struct BuildOutput {
    /// Original storage codec bytes, suitable for caller-side export without decoding.
    /// Empty when `BuildInput::include_snapshot` is false.
    pub snapshot: Vec<u8>,
    /// Problem tree projection; empty when `BuildInput::include_problems` is false.
    pub problems: ViewOutput,
    /// Structured problems derived from the graph via the shared problem analyzer.
    #[serde(default)]
    pub issues: Vec<ProblemRecord>,
    /// Requested live view projection when `BuildInput::view` is supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<ViewOutput>,
    pub identification_failures: usize,
}
#[derive(Debug, Serialize, Deserialize)]
pub enum GraphInput {
    File(PathBuf),
    Bytes(Vec<u8>),
}
#[derive(Debug, Serialize, Deserialize)]
pub struct InspectInput {
    pub graph: GraphInput,
    pub action: InspectAction,
}
#[derive(Debug, Serialize, Deserialize)]
pub enum InspectAction {
    Stats,
    View(ViewInput),
}
#[derive(Debug, Serialize, Deserialize)]
pub enum InspectOutput {
    Stats(Statistics),
    View(ViewOutput),
}
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Statistics {
    pub nodes: usize,
    pub empty_nodes: usize,
    pub external: usize,
    pub primary: usize,
    pub nested: usize,
    pub edges: usize,
    pub identification_failures: usize,
}
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ViewInput {
    pub targets: Vec<Identifier>,
    pub reverse: bool,
    pub ignore_isolated_root: bool,
    pub filter: FilterInput,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct ViewOutput {
    pub trees: Vec<Vec<TreeEntry>>,
    pub identification_failures: usize,
    pub reverse: bool,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct TreeEntry {
    /// Earlier entry in this tree; layout is exclusively a frontend concern.
    pub parent: Option<usize>,
    pub last: bool,
    pub label: TreeLabel,
}
#[derive(Debug, Serialize, Deserialize)]
pub enum TreeLabel {
    Node {
        identifier: Identifier,
        root: bool,
        candidates: CandidateSummary,
        /// Derived from the full node, never from the filtered candidate display.
        duplicate_primary: Option<usize>,
        relation: Option<Dependency>,
        state: Option<MatchState>,
        folded: Option<Fold>,
    },
    Candidate {
        candidate: CandidateView,
        relation: Option<Dependency>,
        state: Option<MatchState>,
    },
}
#[derive(Debug, Serialize, Deserialize)]
pub enum CandidateSummary {
    Missing,
    One(CandidateView),
    Multiple(usize),
}
#[derive(Debug, Serialize, Deserialize)]
pub enum CandidateView {
    External { version: Option<String> },
    Primary { version: String },
    Nested { version: String },
}
#[derive(Debug, Serialize, Deserialize)]
pub enum Fold {
    Cycle,
    Shared,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchState {
    Matched,
    Unmatched,
    Unknown,
}
impl From<DependencyMatch> for MatchState {
    fn from(value: DependencyMatch) -> Self {
        match value {
            DependencyMatch::Matched => Self::Matched,
            DependencyMatch::Unmatched => Self::Unmatched,
            DependencyMatch::Unknown => Self::Unknown,
        }
    }
}
