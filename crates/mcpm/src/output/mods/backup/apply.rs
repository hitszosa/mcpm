//! Output contract (`Console` and `JSON`) for `mcpm-tools mods backup apply`.

use std::io::{self, Write};

use kacco::operations::mods::backup::{FileDisposition, FileSource, Outcome};

use super::shared::{
    self, TransferStats, write_file_record, write_hard_link_tip, write_transfer_sizes,
};
use crate::{
    display::{console::ConsoleWriter, style::text},
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

/// Supported output modes for `mods backup apply` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified output model for `mods backup apply` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) outcome: &'a Outcome,
    pub(crate) details: bool,
}

/// Stable JSON wire specification for `mods backup apply --json`.
pub(crate) mod json {
    use super::shared;
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm-tools mods backup apply --json`.
        pub(crate) struct Apply {
            operation: String,
            destination: String,
            checksum: String,
            file_count: usize,
            manifest_size: u64,
            size: u128,
            actual_size: u128,
            shared_size: u128,
            copied: usize,
            hard_linked: usize,
            from_backup: usize,
            from_cache: usize,
            files: [shared::json::BackupFile],
        }
    }

    impl JsonOutput for Apply {}
}

impl ToJson for Output<'_> {
    type Spec = json::Apply;

    fn to_json(&self) -> Self::Spec {
        let stats = TransferStats::from_backend(self.outcome);
        json::Apply {
            operation: "apply".to_owned(),
            destination: self.outcome.destination().to_string_lossy().into_owned(),
            checksum: self.outcome.manifest().checksum().to_string(),
            file_count: stats.file_count,
            manifest_size: stats.manifest_size,
            size: stats.size,
            actual_size: stats.actual_size,
            shared_size: stats.shared_size,
            copied: stats.copied,
            hard_linked: stats.hard_linked,
            from_backup: stats.from_backup,
            from_cache: stats.from_cache,
            files: shared::backup_files_to_json(self.outcome),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let stats = TransferStats::from_backend(self.outcome);
        let style = mode.style();
        let mut console = ConsoleWriter::new(out);
        if mode == ConsoleMode::Interactive {
            writeln!(console)?;
        }
        writeln!(console, "{}", style.success("The backup was applied successfully."))?;
        {
            let mut fields = console.subwriter();
            writeln!(
                fields,
                "Destination: {}",
                style.muted(text(&self.outcome.destination().to_string_lossy()))
            )?;
            writeln!(fields, "Files: {}", style.important(stats.file_count))?;
            write_transfer_sizes(
                &mut fields,
                stats.size,
                stats.actual_size,
                stats.shared_size,
                self.outcome.operation(),
                &style,
            )?;
            writeln!(fields, "From backup: {}", stats.from_backup)?;
            writeln!(fields, "From cache: {}", stats.from_cache)?;
            writeln!(fields, "Copied: {}", stats.copied)?;
            writeln!(fields, "Hard linked: {}", stats.hard_linked)?;
            writeln!(
                fields,
                "Checksum: {}",
                style.muted(self.outcome.manifest().checksum())
            )?;
        }
        if mode == ConsoleMode::Interactive && stats.hard_linked > 0 {
            write_hard_link_tip(
                &mut console,
                stats.shared_size,
                self.outcome.operation(),
                &style,
            )?;
        }
        if self.details {
            for (record, disposition) in self.outcome.files() {
                writeln!(console)?;
                match disposition {
                    FileDisposition::CacheOnly => {
                        write_file_record(&mut console, record, None, &style)?;
                        writeln!(console.subwriter(), "Method: cache-only")?;
                    }
                    FileDisposition::Transferred { source, method } => {
                        write_file_record(
                            &mut console,
                            record,
                            Some((method.into(), self.outcome.operation())),
                            &style,
                        )?;
                        let source_label = match source {
                            FileSource::Backup => "backup",
                            FileSource::Cache => "cache",
                        };
                        writeln!(console.subwriter(), "Source: {source_label}")?;
                    }
                }
            }
        }
        Ok(())
    }
}
