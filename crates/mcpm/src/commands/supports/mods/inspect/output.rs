//! Console and Raw rendering of validated inspection events and frontend exit policy.

use std::io::{self, Write};

use anyhow::{Context, Result};
use thiserror::Error;

use super::{Display, Event, deps, info};
use crate::{commands::supports::mods::ignored_output, terminal};

/// Keeps diagnostics, styling, path display and final exit policy in the frontend.
pub(in crate::commands) struct Presentation<'a> {
    display: Display<'a>,
    remote: bool,
    written: bool,
    header_written: bool,
    failed: usize,
    progress: Option<crate::progress::Progress>,
}

impl<'a> Presentation<'a> {
    pub(in crate::commands) fn new(display: Display<'a>, remote: bool) -> Self {
        Self {
            display,
            remote,
            written: false,
            header_written: false,
            failed: 0,
            progress: None,
        }
    }

    pub(in crate::commands) fn event(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Scan { completed, total } => {
                if completed == 0 {
                    tracing::debug!(total, "Started inspection scan progress");
                    let progress = crate::progress::Progress::new(
                        "Scanning mod directory...",
                        "Identifying mods",
                    );
                    progress.set_total(total);
                    self.progress = Some(progress);
                }
                if let Some(progress) = &self.progress {
                    progress.set_position(completed);
                }
                if completed == total {
                    self.progress.take();
                    tracing::debug!(total, "Completed inspection scan progress");
                }
            }
            Event::Error { error } => {
                let error = error.into_inner();
                match &self.progress {
                    Some(progress) => progress.report(&error),
                    None => crate::diagnostics::error(&error),
                }
            }
            Event::File { file, .. } => {
                let raw = !terminal::stdout_is_tty();
                if !raw && matches!(self.display, Display::Info) && file.metadata.is_empty() {
                    return Ok(());
                }
                let mut stdout = io::stdout().lock();
                if raw {
                    match self.display {
                        Display::Info => info::write_raw(&mut stdout, &file),
                        Display::Dependencies { paths, headers } => {
                            if headers && !self.header_written {
                                writeln!(stdout, "{}", deps::RAW_HEADER)?;
                                self.header_written = true;
                            }
                            deps::write_raw(&mut stdout, &file, paths)
                        }
                    }
                    .with_context(|| format!("failed to write {}", self.display.description()))?;
                } else {
                    if self.written {
                        writeln!(stdout).context("failed to write mod inspection separator")?;
                    }
                    match self.display {
                        Display::Info => info::write_info(&mut stdout, &file),
                        Display::Dependencies { paths, .. } => {
                            deps::write_deps(&mut stdout, &file, paths)
                        }
                    }
                    .with_context(|| format!("failed to write {}", self.display.description()))?;
                }
                stdout
                    .flush()
                    .context("failed to flush mod inspection output")?;
                self.written = true;
            }
            Event::Done {
                failed,
                ignored,
                cache,
                ..
            } => {
                if terminal::stdout_is_tty() && matches!(self.display, Display::Info) {
                    let mut stdout = io::stdout().lock();
                    ignored_output::write_loader_filtered(&mut stdout, ignored, &[])
                        .context("failed to write ignored mod files summary")?;
                    if let Some(cache) = cache {
                        super::super::reuse::write_summary(&mut stdout, cache)?;
                    }
                    stdout.flush().context("failed to flush mod information")?;
                }
                self.failed = failed;
            }
        }
        Ok(())
    }

    pub(in crate::commands) fn finish(self) -> Result<()> {
        let failed = self.failed;
        if failed == 0 {
            return Ok(());
        }
        let error: anyhow::Error = match self.display {
            Display::Info => InspectionError::FailedInfo { count: failed },
            Display::Dependencies { .. } => InspectionError::FailedDependencies { count: failed },
        }
        .into();
        Err(if self.remote {
            crate::diagnostics::RemoteError::wrap(error)
        } else {
            error
        })
    }
}

#[derive(Debug, Error)]
enum InspectionError {
    #[error("mod inspection completed with {count} input or identification failure(s)")]
    FailedInfo { count: usize },
    #[error("dependency inspection completed with {count} input or identification failure(s)")]
    FailedDependencies { count: usize },
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use mcpm_backend::operations::mods::loading::inspection::{Declaration, File, Metadata};
    use mcpm_lib::local::mcmod::{
        ModInfo, VersionConstraint, VersionOperator,
        dependency::{Dependency, DependencyKind, DependencySide},
    };

    use super::*;
    use crate::commands::supports::mods::source_path::PathArgs;

    #[derive(Parser)]
    struct PathCli {
        #[command(flatten)]
        paths: PathArgs,
    }

    fn path_args(style: &str) -> PathArgs {
        PathCli::parse_from(["test", "--path-style", style]).paths
    }

    #[test]
    fn raw_ndjson_preserves_nested_declarations_and_failed_loader_only_files() {
        let multi = File {
            path: "mods/example.jar".into(),
            filename: "example.jar".into(),
            enabled: true,
            metadata: vec![Metadata {
                loader: "fabric".into(),
                loader_name: "Fabric".into(),
                records: vec![Declaration {
                    info: ModInfo {
                        name: "Example".into(),
                        modid: "example".into(),
                        version: "1.0.0".into(),
                        dependencies: Vec::new(),
                    },
                    source: vec!["META-INF/jars/nested.jar".into()],
                }],
            }],
            failed_loaders: vec!["forge".into()],
        };
        let failed_only = File {
            path: "mods/broken.jar.disabled".into(),
            filename: "broken.jar.disabled".into(),
            enabled: false,
            metadata: Vec::new(),
            failed_loaders: vec!["neoforge".into()],
        };

        let mut out = Vec::new();
        info::write_raw(&mut out, &multi).unwrap();
        info::write_raw(&mut out, &failed_only).unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 2);

        let parsed_multi: File = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(parsed_multi.path, "mods/example.jar");
        assert!(parsed_multi.enabled);
        assert_eq!(parsed_multi.metadata.len(), 1);
        assert_eq!(
            parsed_multi.metadata[0].records[0].source,
            vec!["META-INF/jars/nested.jar"]
        );
        assert_eq!(parsed_multi.failed_loaders, vec!["forge"]);

        let parsed_failed: File = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(parsed_failed.path, "mods/broken.jar.disabled");
        assert!(!parsed_failed.enabled);
        assert!(parsed_failed.metadata.is_empty());
        assert_eq!(parsed_failed.failed_loaders, vec!["neoforge"]);
    }

    #[test]
    fn raw_deps_tsv_emits_nine_columns_and_skips_mods_without_dependencies() {
        let file = File {
            path: "mods\\pack.jar".into(),
            filename: "pack.jar".into(),
            enabled: true,
            metadata: vec![Metadata {
                loader: "fabric".into(),
                loader_name: "Fabric".into(),
                records: vec![
                    Declaration {
                        info: ModInfo {
                            name: "No Deps".into(),
                            modid: "empty_mod".into(),
                            version: "0.1.0".into(),
                            dependencies: Vec::new(),
                        },
                        source: Vec::new(),
                    },
                    Declaration {
                        info: ModInfo {
                            name: "With Deps".into(),
                            modid: "dep_mod".into(),
                            version: "2.0\tdev".into(),
                            dependencies: vec![
                                Dependency {
                                    id: "fabric-api".into(),
                                    kind: DependencyKind::Required,
                                    version_requirement: VersionConstraint::Compare {
                                        operator: VersionOperator::GreaterOrEqual,
                                        version: "0.100.0".into(),
                                    },
                                    side: Some(DependencySide::Client),
                                    ordering: None,
                                    reason: None,
                                },
                                Dependency {
                                    id: "legacy".into(),
                                    kind: DependencyKind::Breaks,
                                    version_requirement: VersionConstraint::Any,
                                    side: None,
                                    ordering: None,
                                    reason: None,
                                },
                            ],
                        },
                        source: vec!["META-INF/jars/child.jar".into()],
                    },
                ],
            }],
            failed_loaders: Vec::new(),
        };

        let mut out = Vec::new();
        writeln!(out, "{}", deps::RAW_HEADER).unwrap();
        deps::write_raw(&mut out, &file, &path_args("full")).unwrap();
        let rendered = String::from_utf8(out).unwrap();
        assert_eq!(
            rendered,
            concat!(
                "path\tsource\tloader\tmodid\tversion\tdep_kind\tdep_modid\tversion_req\tside\n",
                "mods\\\\pack.jar\tmods\\\\pack.jar!META-INF/jars/child.jar\tfabric\tdep_mod\t2.0\\tdev\trequired\tfabric-api\t>=0.100.0\tclient\n",
                "mods\\\\pack.jar\tmods\\\\pack.jar!META-INF/jars/child.jar\tfabric\tdep_mod\t2.0\\tdev\tbreaks\tlegacy\t*\t\n",
            )
        );

        let mut inner = Vec::new();
        deps::write_raw(&mut inner, &file, &path_args("inner")).unwrap();
        let first_row: Vec<_> = String::from_utf8(inner)
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .split('\t')
            .map(str::to_owned)
            .collect();
        assert_eq!(first_row[1], "child.jar");
    }
}
