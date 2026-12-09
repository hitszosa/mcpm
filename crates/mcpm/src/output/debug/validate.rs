//! Output contract for `debug validate` (`Console`, `TSV`, and `JSON`).

use std::{
    io::{self, Write},
    path::Path,
};

use clap::ValueEnum;

use crate::{
    display::style::{OutputStyle, text},
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson, ToTsv, TsvColumn, tsv},
};

/// Supported output modes for `debug validate` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Selectable TSV columns for `debug validate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum ValidateColumn {
    File,
    Status,
    Sha256,
    Error,
}

impl ValidateColumn {
    /// Default TSV columns (all 4 columns).
    pub(crate) const DEFAULTS: &'static [Self] = Self::ALL;
}

impl TsvColumn for ValidateColumn {
    const ALL: &'static [Self] = &[Self::File, Self::Status, Self::Sha256, Self::Error];

    fn name(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Status => "status",
            Self::Sha256 => "sha256",
            Self::Error => "error",
        }
    }
}

/// Verification outcome for a single manifest-listed file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileStatus {
    Ok,
    Failed,
}

impl FileStatus {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Failed => "failed",
        }
    }
}

/// Single verified manifest entry.
#[derive(Debug, Clone)]
pub(crate) struct ValidatedFile {
    pub(crate) path: String,
    pub(crate) sha256: String,
    pub(crate) status: FileStatus,
    pub(crate) error: Option<String>,
}

/// Unified non-interactive output model for `debug validate`.
pub(crate) struct Output<'a> {
    pub(crate) root: &'a Path,
    pub(crate) exact: bool,
    pub(crate) files: &'a [ValidatedFile],
    pub(crate) extra: &'a [String],
}

impl Output<'_> {
    pub(crate) fn checked(&self) -> usize {
        self.files.len()
    }

    pub(crate) fn failed(&self) -> usize {
        self.files
            .iter()
            .filter(|item| item.status == FileStatus::Failed)
            .count()
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.failed() == 0 && self.extra.is_empty()
    }
}

/// Stable JSON wire specifications for `debug validate --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `debug validate --json`.
        pub(crate) struct Validate {
            valid: bool,
            root: String,
            exact: bool,
            checked: usize,
            failed: usize,
            extra: [String],
            files: [File {
                path: String,
                sha256: String,
                status: #[serde(rename_all = "snake_case")] enum {
                    Ok,
                    Failed,
                },
                error: Option<String>,
            }],
        }
    }

    impl JsonOutput for Validate {}
}

impl ToJson for Output<'_> {
    type Spec = json::Validate;

    fn to_json(&self) -> Self::Spec {
        use json::validate::{File, file::Status};

        json::Validate {
            valid: self.is_valid(),
            root: self.root.to_string_lossy().into_owned(),
            exact: self.exact,
            checked: self.checked(),
            failed: self.failed(),
            extra: self.extra.to_vec(),
            files: self
                .files
                .iter()
                .map(|item| File {
                    path: item.path.clone(),
                    sha256: item.sha256.clone(),
                    status: match item.status {
                        FileStatus::Ok => Status::Ok,
                        FileStatus::Failed => Status::Failed,
                    },
                    error: item.error.clone(),
                })
                .collect(),
        }
    }
}

impl ToTsv for Output<'_> {
    type Column = ValidateColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        tsv::write_columns_header(out, headers, columns)?;
        for item in self.files {
            tsv::write_columns_row(out, columns, |col| match col {
                ValidateColumn::File => item.path.as_str(),
                ValidateColumn::Status => item.status.as_str(),
                ValidateColumn::Sha256 => item.sha256.as_str(),
                ValidateColumn::Error => item.error.as_deref().unwrap_or(""),
            })?;
        }
        for extra in self.extra {
            let message = extra_error_message(extra);
            tsv::write_columns_row(out, columns, |col| match col {
                ValidateColumn::File => extra.as_str(),
                ValidateColumn::Status => "extra",
                ValidateColumn::Sha256 => "",
                ValidateColumn::Error => message.as_str(),
            })?;
        }
        Ok(())
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let root_str = self.root.to_string_lossy();
        match mode {
            ConsoleMode::Plain => {
                for item in self.files {
                    match item.status {
                        FileStatus::Ok => writeln!(out, "ok {}", text(&item.path))?,
                        FileStatus::Failed => writeln!(
                            out,
                            "failed {}: {}",
                            text(&item.path),
                            text(item.error.as_deref().unwrap_or("validation failed"))
                        )?,
                    }
                }
                for extra in self.extra {
                    writeln!(
                        out,
                        "extra {}: {}",
                        text(extra),
                        text(&extra_error_message(extra))
                    )?;
                }
                writeln!(
                    out,
                    "summary: valid={} root={} exact={} checked={} failed={} extra={}",
                    self.is_valid(),
                    text(&root_str),
                    self.exact,
                    self.checked(),
                    self.failed(),
                    self.extra.len(),
                )?;
                Ok(())
            }
            ConsoleMode::Interactive => {
                let style = OutputStyle::new();
                for item in self.files {
                    match item.status {
                        FileStatus::Ok => {
                            writeln!(
                                out,
                                "{} {}",
                                style.success("ok"),
                                style.normal(text(&item.path))
                            )?;
                        }
                        FileStatus::Failed => {
                            let message = item.error.as_deref().unwrap_or("validation failed");
                            writeln!(
                                out,
                                "{} {}: {}",
                                style.danger("failed"),
                                style.normal(text(&item.path)),
                                style.danger(text(message)),
                            )?;
                        }
                    }
                }
                for extra in self.extra {
                    writeln!(
                        out,
                        "{} {}: {}",
                        style.danger("extra"),
                        style.normal(text(extra)),
                        style.danger(text(&extra_error_message(extra))),
                    )?;
                }
                if self.is_valid() {
                    writeln!(
                        out,
                        "{} {} files in {}.",
                        style.success("Validated"),
                        self.checked(),
                        style.muted(text(&root_str)),
                    )?;
                } else {
                    writeln!(
                        out,
                        "{} {} failed, {} extra in {}.",
                        style.danger("Validation failed:"),
                        self.failed(),
                        self.extra.len(),
                        style.muted(text(&root_str)),
                    )?;
                }
                Ok(())
            }
        }
    }
}

fn extra_error_message(path: &str) -> String {
    format!("bin entry is not listed in manifest.json: {path}")
}
