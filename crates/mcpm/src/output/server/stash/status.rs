//! Output contract and Console/JSON renderers for `mcpm stash status`.

use std::io::{self, Write};

use kacco::operations::server::stash::{Difference, FileEntry, StatusComparison};

use crate::{
    display::{console::ConsoleWriter, size::size, style::text},
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

/// Supported output modes for `mcpm stash status` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified non-interactive output model for `mcpm stash status` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) status: &'a StatusComparison,
}

/// Stable JSON wire specifications for `mcpm stash status --json`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, server::stash::shared};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object emitted by `mcpm stash status --json`.
        pub(crate) struct Status {
            state: #[serde(rename_all = "snake_case")] enum {
                Clean,
                Modified,
                Untracked,
            },
            head: Option<shared::json::StashSnapshot>,
            expected_checksum: Option<String>,
            actual_checksum: Option<String>,
            differences: [{
                change: #[serde(rename_all = "snake_case")] enum {
                    Added,
                    Removed,
                    Modified,
                },
                path: String,
                expected: Option<FileDigest>,
                actual: Option<FileDigest>,
            }],
        }

        /// Per-file size and BLAKE3 digest for one side of a workspace difference.
        pub(crate) struct FileDigest {
            size: u64,
            blake3: String,
        }
    }

    impl JsonOutput for Status {}
}

impl ToJson for Output<'_> {
    type Spec = json::Status;

    fn to_json(&self) -> Self::Spec {
        use json::{
            FileDigest,
            status::{
                DifferencesItem, State,
                differences_item::Change,
            },
        };

        let digest = |entry: &FileEntry| FileDigest {
            size: entry.size,
            blake3: entry.blake3.clone(),
        };

        let state = match &self.status.comparison {
            None => State::Untracked,
            Some(comparison) if comparison.expected == comparison.actual => State::Clean,
            Some(_) => State::Modified,
        };
        let head = self.status.head.as_ref().map(ToJson::to_json);
        let (expected_checksum, actual_checksum, differences) = match &self.status.comparison {
            Some(comparison) => (
                Some(comparison.expected.clone()),
                Some(comparison.actual.clone()),
                comparison
                    .differences
                    .iter()
                    .map(|difference| match difference {
                        Difference::Missing { expected } => DifferencesItem {
                            change: Change::Removed,
                            path: expected.path.clone(),
                            expected: Some(digest(expected)),
                            actual: None,
                        },
                        Difference::Unexpected { actual } => DifferencesItem {
                            change: Change::Added,
                            path: actual.path.clone(),
                            expected: None,
                            actual: Some(digest(actual)),
                        },
                        Difference::Changed { expected, actual } => DifferencesItem {
                            change: Change::Modified,
                            path: actual.path.clone(),
                            expected: Some(digest(expected)),
                            actual: Some(digest(actual)),
                        },
                    })
                    .collect(),
            ),
            None => (None, None, Vec::new()),
        };

        json::Status {
            state,
            head,
            expected_checksum,
            actual_checksum,
            differences,
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let state = match &self.status.comparison {
            None => "untracked",
            Some(comparison) if comparison.expected == comparison.actual => "clean",
            Some(_) => "modified",
        };
        let style = mode.style();
        let mut console = ConsoleWriter::new(out);

        writeln!(
            console,
            "Status: {}",
            if state == "clean" {
                style.success(state)
            } else {
                style.warning(state)
            }
        )?;

        match &self.status.head {
            Some(head) => {
                writeln!(console, "HEAD: {}", style.primary(text(&head.name)))?;
                let mut fields = console.subwriter();
                match mode {
                    ConsoleMode::Interactive => {
                        writeln!(fields, "{}", style.muted(head.id))?;
                    }
                    ConsoleMode::Plain => {
                        writeln!(fields, "ID: {}", head.id)?;
                        writeln!(fields, "Created: {}", text(&head.created_at))?;
                        writeln!(fields, "Backup: {}", head.backup_id)?;
                    }
                }
            }
            None => {
                writeln!(console, "HEAD: {}", style.muted("none"))?;
            }
        }

        if let Some(comparison) = &self.status.comparison {
            if comparison.expected == comparison.actual {
                writeln!(console, "Checksum: {}", style.muted(&comparison.expected))?;
                if mode == ConsoleMode::Plain {
                    writeln!(console, "Differences: 0")?;
                }
            } else {
                writeln!(
                    console,
                    "Expected checksum: {}",
                    style.muted(&comparison.expected)
                )?;
                writeln!(
                    console,
                    "Actual checksum: {}",
                    style.muted(&comparison.actual)
                )?;
                match mode {
                    ConsoleMode::Plain => {
                        writeln!(console, "Differences ({}):", comparison.differences.len())?;
                        let mut diffs = console.subwriter();
                        for difference in &comparison.differences {
                            write_difference_plain(&mut diffs, difference)?;
                        }
                    }
                    ConsoleMode::Interactive => {
                        for difference in &comparison.differences {
                            write_difference_interactive(&mut console, difference, &style)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

fn write_difference_plain(out: &mut ConsoleWriter<'_>, difference: &Difference) -> io::Result<()> {
    match difference {
        Difference::Missing { expected } => {
            writeln!(out, "removed: {}", text(&expected.path))?;
            let mut fields = out.subwriter();
            writeln!(
                fields,
                "Expected: {} bytes, blake3={}",
                expected.size, expected.blake3
            )?;
        }
        Difference::Unexpected { actual } => {
            writeln!(out, "added: {}", text(&actual.path))?;
            let mut fields = out.subwriter();
            writeln!(
                fields,
                "Actual: {} bytes, blake3={}",
                actual.size, actual.blake3
            )?;
        }
        Difference::Changed { expected, actual } => {
            writeln!(out, "modified: {}", text(&actual.path))?;
            let mut fields = out.subwriter();
            writeln!(
                fields,
                "Expected: {} bytes, blake3={}",
                expected.size, expected.blake3
            )?;
            writeln!(
                fields,
                "Actual: {} bytes, blake3={}",
                actual.size, actual.blake3
            )?;
        }
    }
    Ok(())
}

fn write_difference_interactive(
    out: &mut ConsoleWriter<'_>,
    difference: &Difference,
    style: &crate::display::style::OutputStyle,
) -> io::Result<()> {
    match difference {
        Difference::Missing { expected } => {
            writeln!(out, "Removed: {}", style.important(text(&expected.path)))?;
            let mut fields = out.subwriter();
            writeln!(
                fields,
                "Expected size: {}",
                size(u128::from(expected.size), style)
            )?;
            writeln!(fields, "Expected BLAKE3: {}", style.muted(&expected.blake3))?;
        }
        Difference::Unexpected { actual } => {
            writeln!(out, "Added: {}", style.important(text(&actual.path)))?;
            let mut fields = out.subwriter();
            writeln!(
                fields,
                "Actual size: {}",
                size(u128::from(actual.size), style)
            )?;
            writeln!(fields, "Actual BLAKE3: {}", style.muted(&actual.blake3))?;
        }
        Difference::Changed { expected, actual } => {
            writeln!(out, "Modified: {}", style.important(text(&actual.path)))?;
            let mut fields = out.subwriter();
            writeln!(
                fields,
                "Expected size: {}",
                size(u128::from(expected.size), style)
            )?;
            writeln!(
                fields,
                "Actual size: {}",
                size(u128::from(actual.size), style)
            )?;
            writeln!(fields, "Expected BLAKE3: {}", style.muted(&expected.blake3))?;
            writeln!(fields, "Actual BLAKE3: {}", style.muted(&actual.blake3))?;
        }
    }
    Ok(())
}
