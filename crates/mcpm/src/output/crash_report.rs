//! Output contract for `crash-report info` (`Console`, `TSV`, and `JSON`).

use std::{
    io::{self, Write},
    path::Path,
};

use chrono::{NaiveDateTime, Timelike};
use clap::ValueEnum;
use kacco::operations::crashreport::{CrashReportAnalysis, CrashReportType};

use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
    },
    output::{ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson, ToTsv, TsvColumn, tsv},
};

/// Supported output modes for `crash-report info` (`Console` on TTY, `TSV` on non-TTY, explicit `JSON`).
pub(crate) const INFO_MODE: ModeSpec = ModeSpec::table();

/// Selectable TSV columns for `crash-report info`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum InfoColumn {
    Type,
    Time,
    Description,
    Path,
}

impl InfoColumn {
    /// Default TSV columns when neither `--columns` nor `--column` is specified.
    pub(crate) const DEFAULTS: &'static [Self] = &[Self::Type, Self::Time, Self::Description];
}

impl TsvColumn for InfoColumn {
    const ALL: &'static [Self] = &[Self::Type, Self::Time, Self::Description, Self::Path];

    fn name(self) -> &'static str {
        match self {
            Self::Type => "type",
            Self::Time => "time",
            Self::Description => "description",
            Self::Path => "path",
        }
    }
}

/// Unified non-interactive output model for `crash-report info`.
pub(crate) struct InfoOutput<'a> {
    pub(crate) path: &'a Path,
    pub(crate) analysis: &'a CrashReportAnalysis,
}

/// Stable JSON wire specifications for `crash-report info --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `crash-report info --json`.
        pub(crate) struct Info {
            path: String,
            "type" as report_type: #[serde(rename_all = "snake_case")] enum {
                Watchdog,
                Others,
                Unknown,
            },
            time: Option<String>,
            description: Option<String>,
        }
    }

    impl JsonOutput for Info {}
}

impl ToJson for InfoOutput<'_> {
    type Spec = json::Info;

    fn to_json(&self) -> Self::Spec {
        use json::info::ReportType;

        let report_type = match self.analysis.report_type {
            CrashReportType::Watchdog => ReportType::Watchdog,
            CrashReportType::Others => ReportType::Others,
            CrashReportType::Unknown => ReportType::Unknown,
        };
        json::Info {
            path: self.path.to_string_lossy().into_owned(),
            report_type,
            time: self.analysis.time.map(format_time_iso),
            description: self.analysis.desc.clone(),
        }
    }
}

impl ToTsv for InfoOutput<'_> {
    type Column = InfoColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        tsv::write_columns_header(out, headers, columns)?;
        let type_raw = self.analysis.report_type.stable_label();
        let formatted_time = self.analysis.time.map(format_time_space);
        let time_str = formatted_time.as_deref().unwrap_or("");
        let desc_str = self.analysis.desc.as_deref().unwrap_or("");
        let path_str = self.path.to_string_lossy();
        tsv::write_columns_row(out, columns, |col| match col {
            InfoColumn::Type => type_raw,
            InfoColumn::Time => time_str,
            InfoColumn::Description => desc_str,
            InfoColumn::Path => path_str.as_ref(),
        })
    }
}

impl ToConsole for InfoOutput<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let formatted_time = self.analysis.time.map(format_time_space);
        let path_str = self.path.to_string_lossy();
        match mode {
            ConsoleMode::Plain => {
                writeln!(out, "Crash Report at {}", text(&path_str))?;
                writeln!(out, "  Type: {}", self.analysis.report_type.stable_label())?;
                writeln!(
                    out,
                    "  Time: {}",
                    formatted_time.as_deref().unwrap_or("unknown")
                )?;
                writeln!(
                    out,
                    "  Description: {}",
                    self.analysis
                        .desc
                        .as_deref()
                        .map(text)
                        .unwrap_or_else(|| "unknown".to_owned())
                )?;
                Ok(())
            }
            ConsoleMode::Interactive => {
                let style = OutputStyle::new();
                let mut console = ConsoleWriter::new(out);
                writeln!(
                    console,
                    "{} {} {}",
                    style.primary("Crash Report"),
                    style.normal("at"),
                    style.muted(text(&path_str))
                )?;

                let mut fields = console.subwriter();
                let type_display = match self.analysis.report_type {
                    CrashReportType::Watchdog => style.danger("Watchdog"),
                    CrashReportType::Others => style.important("Others"),
                    CrashReportType::Unknown => style.muted("Unknown"),
                };
                writeln!(fields, "{}{}", style.muted("Type: "), type_display)?;

                let time_display = match formatted_time {
                    Some(value) => style.secondary(value),
                    None => style.muted("unknown"),
                };
                writeln!(fields, "{}{}", style.muted("Time: "), time_display)?;

                let desc_display = match self.analysis.desc.as_deref() {
                    Some(value) => style.normal(text(value)),
                    None => style.muted("unknown"),
                };
                writeln!(fields, "{}{}", style.muted("Description: "), desc_display)?;

                Ok(())
            }
        }
    }
}

fn format_time_space(time: NaiveDateTime) -> String {
    format_time_with(time, "%Y-%m-%d %H:%M:%S")
}

fn format_time_iso(time: NaiveDateTime) -> String {
    format_time_with(time, "%Y-%m-%dT%H:%M:%S")
}

fn format_time_with(time: NaiveDateTime, pattern: &str) -> String {
    if time.nanosecond() == 0 {
        time.format(pattern).to_string()
    } else {
        let frac = format!("{:09}", time.nanosecond());
        let frac = frac.trim_end_matches('0');
        format!("{}.{frac}", time.format(pattern))
    }
}
