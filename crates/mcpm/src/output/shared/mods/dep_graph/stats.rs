//! Unified output contract for `mods dep-graph stats` (`Console`, `TSV`, and `JSON`).

use std::io::{self, Write};

use clap::ValueEnum;
use kacco::operations::mods::dep_graph::Statistics;

use crate::output::{
    ConsoleMode, ModeSpec, ToConsole, ToJson, ToTsv, TsvColumn,
    tsv::{write_columns_header, write_columns_row},
};

/// Supported output modes for `mods dep-graph stats` (`Console` on TTY, `TSV` on non-TTY).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Selectable TSV columns for `mods dep-graph stats`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum StatsColumn {
    Nodes,
    Primary,
    Nested,
    External,
    Edges,
    EmptyNodes,
    IdentificationFailures,
}

impl StatsColumn {
    pub(crate) const DEFAULTS: &'static [Self] = Self::ALL;
}

impl TsvColumn for StatsColumn {
    const ALL: &'static [Self] = &[
        Self::Nodes,
        Self::Primary,
        Self::Nested,
        Self::External,
        Self::Edges,
        Self::EmptyNodes,
        Self::IdentificationFailures,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Nodes => "nodes",
            Self::Primary => "primary",
            Self::Nested => "nested",
            Self::External => "external",
            Self::Edges => "edges",
            Self::EmptyNodes => "empty_nodes",
            Self::IdentificationFailures => "identification_failures",
        }
    }
}

/// Unified output model for `mods dep-graph stats` (`Console`, `TSV`, and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) stats: &'a Statistics,
}

/// Stable JSON wire specification for `mods dep-graph stats --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object containing the 7 orthogonal graph statistics counters.
        pub(crate) struct Stats {
            nodes: usize,
            empty_nodes: usize,
            external: usize,
            primary: usize,
            nested: usize,
            edges: usize,
            identification_failures: usize,
        }
    }

    impl JsonOutput for Stats {}
}

impl ToJson for Output<'_> {
    type Spec = json::Stats;

    fn to_json(&self) -> Self::Spec {
        json::Stats {
            nodes: self.stats.nodes,
            empty_nodes: self.stats.empty_nodes,
            external: self.stats.external,
            primary: self.stats.primary,
            nested: self.stats.nested,
            edges: self.stats.edges,
            identification_failures: self.stats.identification_failures,
        }
    }
}

impl ToTsv for Output<'_> {
    type Column = StatsColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        write_columns_header(out, headers, columns)?;
        write_columns_row(out, columns, |column| match column {
            StatsColumn::Nodes => self.stats.nodes.to_string(),
            StatsColumn::Primary => self.stats.primary.to_string(),
            StatsColumn::Nested => self.stats.nested.to_string(),
            StatsColumn::External => self.stats.external.to_string(),
            StatsColumn::Edges => self.stats.edges.to_string(),
            StatsColumn::EmptyNodes => self.stats.empty_nodes.to_string(),
            StatsColumn::IdentificationFailures => self.stats.identification_failures.to_string(),
        })
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let style = mode.style();
        let total_candidates = self.stats.external + self.stats.primary + self.stats.nested;
        writeln!(
            out,
            "{} {}",
            style.muted("Nodes:"),
            style.important(self.stats.nodes)
        )?;
        writeln!(
            out,
            "{} {} {}",
            style.muted("Candidates:"),
            style.important(total_candidates),
            style.muted(format!(
                "(primary: {}, nested: {}, external: {})",
                self.stats.primary, self.stats.nested, self.stats.external
            ))
        )?;
        writeln!(
            out,
            "{} {}",
            style.muted("Edges:"),
            style.important(self.stats.edges)
        )?;
        writeln!(
            out,
            "{} {}",
            style.muted("Empty nodes:"),
            style.important(self.stats.empty_nodes)
        )?;
        writeln!(
            out,
            "{} {}",
            style.muted("Identification failures:"),
            if self.stats.identification_failures > 0 {
                style.warning(self.stats.identification_failures)
            } else {
                style.important(self.stats.identification_failures)
            }
        )
    }
}
