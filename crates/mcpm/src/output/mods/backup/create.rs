//! Output contract (`Console` and `JSON`) for `mcpm-tools mods backup create`.

use std::{
    io::{self, Write},
    path::Path,
};

use kacco::operations::mods::backup::{BackupOperation as Operation, FileDisposition, Outcome};
use kacco_rich::rich;

use super::shared::{
    self, TransferStats, write_file_record, write_hard_link_tip, write_transfer_sizes,
};
use crate::{
    display::{
        console::ConsoleWriter,
        rich::{block, tip},
        style::{OutputStyle, text},
    },
    output::{self, ConsoleMode, ModeSpec, ToConsole, ToJson},
};

/// Supported output modes for `mods backup create` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// Unified output model for `mods backup create` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) outcome: &'a Outcome,
    pub(crate) cache_dir: Option<&'a Path>,
    pub(crate) details: bool,
}

/// Stable JSON wire specification for `mods backup create --json`.
pub(crate) mod json {
    use super::shared;
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `mcpm-tools mods backup create --json`.
        pub(crate) struct Create {
            operation: String,
            storage: #[serde(rename_all = "snake_case")] enum {
                Full,
                CacheOnly,
            },
            destination: String,
            cache_dir: Option<String>,
            checksum: String,
            file_count: usize,
            manifest_size: u64,
            size: u128,
            actual_size: u128,
            shared_size: u128,
            copied: usize,
            hard_linked: usize,
            files: [shared::json::BackupFile],
        }
    }

    impl JsonOutput for Create {}
}

impl ToJson for Output<'_> {
    type Spec = json::Create;

    fn to_json(&self) -> Self::Spec {
        use json::create::Storage;

        let stats = TransferStats::from_backend(self.outcome);
        let storage = match self.outcome.operation() {
            Operation::CreateCacheOnly => Storage::CacheOnly,
            Operation::Create | Operation::Apply => Storage::Full,
        };
        json::Create {
            operation: "create".to_owned(),
            storage,
            destination: self.outcome.destination().to_string_lossy().into_owned(),
            cache_dir: self
                .cache_dir
                .map(|path| path.to_string_lossy().into_owned()),
            checksum: self.outcome.manifest().checksum().to_string(),
            file_count: stats.file_count,
            manifest_size: stats.manifest_size,
            size: stats.size,
            actual_size: stats.actual_size,
            shared_size: stats.shared_size,
            copied: stats.copied,
            hard_linked: stats.hard_linked,
            files: shared::backup_files_to_json(self.outcome),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let stats = TransferStats::from_backend(self.outcome);
        let style = mode.style();
        let mut console = ConsoleWriter::new(out);
        let message = match self.outcome.operation() {
            Operation::CreateCacheOnly => "The manifest-only backup was created successfully.",
            Operation::Create | Operation::Apply => "The backup was created successfully.",
        };
        if mode == ConsoleMode::Interactive {
            writeln!(console)?;
        }
        writeln!(console, "{}", style.success(message))?;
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
            writeln!(fields, "Copied: {}", stats.copied)?;
            writeln!(fields, "Hard linked: {}", stats.hard_linked)?;
            writeln!(
                fields,
                "Checksum: {}",
                style.muted(self.outcome.manifest().checksum())
            )?;
        }
        if mode == ConsoleMode::Interactive {
            if stats.hard_linked > 0 {
                write_hard_link_tip(
                    &mut console,
                    stats.shared_size,
                    self.outcome.operation(),
                    &style,
                )?;
            }
            write_delete_tip(&mut console, self.outcome.operation(), &style)?;
        }
        if self.details {
            for (record, disposition) in self.outcome.files() {
                writeln!(console)?;
                match disposition {
                    FileDisposition::CacheOnly => {
                        write_file_record(&mut console, record, None, &style)?;
                        writeln!(console.subwriter(), "Method: cache-only")?;
                    }
                    FileDisposition::Transferred { method, .. } => {
                        write_file_record(
                            &mut console,
                            record,
                            Some((method.into(), self.outcome.operation())),
                            &style,
                        )?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// Emits the pre-execution `--cache-only` dependency warning on `stderr` in Console mode.
pub(crate) fn write_cache_only_warning() -> io::Result<()> {
    let mut stderr = io::stderr().lock();
    match output::stderr_console_mode() {
        ConsoleMode::Interactive => {
            let warning = rich!(
                "[Warning:](warning) `--cache-only` saves only a manifest. Any referenced file contents
                 are required in cache for restoration. Cache cleanup, loss or corruption may make
                 restoration impossible. Copying the manifest does not copy those contents."
            );
            block(
                &mut ConsoleWriter::new(&mut stderr),
                &warning,
                &OutputStyle::stderr(),
            )
        }
        ConsoleMode::Plain => writeln!(
            stderr,
            "Warning: --cache-only saves only a manifest. Any referenced file contents are required in cache for restoration. Cache cleanup, loss or corruption may make restoration impossible. Copying the manifest does not copy those contents."
        ),
    }
}

/// Emits the post-creation `--cache-only` cache-location notice on `stderr` in Console mode.
pub(crate) fn write_cache_only_created(cache: &Path, empty: bool) -> io::Result<()> {
    let mut stderr = io::stderr().lock();
    let cache_text = text(&cache.to_string_lossy());
    match output::stderr_console_mode() {
        ConsoleMode::Interactive => {
            let mut console = ConsoleWriter::new(&mut stderr);
            let style = OutputStyle::stderr();
            let cache_display = cache.to_string_lossy();
            let mut notice = rich!("Manifest-only backup created. Cache: `{cache_display}`");
            notice.extend(if empty {
                rich!(
                    "The manifest is empty; no cached file contents are required for restoration."
                )
            } else {
                rich!(
                    "[Keep the referenced cache contents to restore this backup. Copying the manifest
                     alone is not a complete backup.](warning)"
                )
            });
            block(&mut console, &notice, &style)
        }
        ConsoleMode::Plain => {
            writeln!(stderr, "Manifest-only backup created. Cache: {cache_text}")?;
            if empty {
                writeln!(
                    stderr,
                    "The manifest is empty; no cached file contents are required for restoration."
                )
            } else {
                writeln!(
                    stderr,
                    "Keep the referenced cache contents to restore this backup. Copying the manifest alone is not a complete backup."
                )
            }
        }
    }
}

fn write_delete_tip(
    out: &mut ConsoleWriter<'_>,
    operation: Operation,
    style: &OutputStyle,
) -> io::Result<()> {
    let tools = crate::program::try_roots()
        .map(|roots| roots.tools.to_string())
        .unwrap_or_else(|| "mcpm-tools".to_owned());
    let delete = if operation == Operation::CreateCacheOnly {
        rich!("Use `{tools} mods backup delete <BACKUP>` to delete this backup.")
    } else if cfg!(unix) {
        rich!(
            "Use `{tools} mods backup delete <BACKUP>` to delete this backup.
             Its default permissions prevent ordinary recursive deletion."
        )
    } else {
        rich!(
            "Use `{tools} mods backup delete <BACKUP>` to delete this backup.
             This command handles the backup's directory protection."
        )
    };
    tip(out, &delete, style)
}
