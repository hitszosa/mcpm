//! Output contract (`Console` and `JSON`) for `mcpm-tools mods backup delete`.

use std::{
    io::{self, Write},
    path::Path,
};

use kacco_rich::rich;

use crate::{
    display::{console::ConsoleWriter, rich::block, style::text},
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson, shared::error},
};

/// Supported output modes for `mods backup delete` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// One backup deletion entry for streaming Console output or JSON array assembly.
pub(crate) struct Entry<'a> {
    pub(crate) path: &'a Path,
    pub(crate) deleted: bool,
    pub(crate) error_json: Option<error::json::Error>,
}

impl Entry<'_> {
    /// Streams one deletion result block in Console mode (`Interactive` or `Plain`).
    pub(crate) fn write_console(
        &self,
        out: &mut impl Write,
        mode: ConsoleMode,
        first: bool,
    ) -> io::Result<()> {
        let style = mode.style();
        let mut console = ConsoleWriter::new(out);
        if mode == ConsoleMode::Interactive || !first {
            writeln!(console)?;
        }
        writeln!(
            console,
            "Backup: {}",
            style.primary(text(&self.path.to_string_lossy()))
        )?;
        let mut fields = console.subwriter();
        match mode {
            ConsoleMode::Interactive => {
                let message = if self.deleted {
                    rich!("[The backup was deleted successfully.](success)")
                } else {
                    rich!("[The backup could not be deleted.](danger)")
                };
                block(&mut fields, &message, &style)
            }
            ConsoleMode::Plain => {
                let message = if self.deleted {
                    "The backup was deleted successfully."
                } else {
                    "The backup could not be deleted."
                };
                writeln!(fields, "{message}")
            }
        }
    }

    /// Projects this entry into its stable JSON array element.
    pub(crate) fn to_json_item(&self) -> json::Item {
        use json::item::Status;

        json::Item {
            backup: self.path.to_string_lossy().into_owned(),
            status: if self.deleted {
                Status::Deleted
            } else {
                Status::Failed
            },
            error: self.error_json.clone(),
        }
    }
}

/// Unified batch output model for `mods backup delete` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) items: &'a [Entry<'a>],
}

/// Stable JSON wire specification for `mods backup delete --json`.
pub(crate) mod json {
    use crate::output::{json::JsonOutput, shared::error};

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Per-backup JSON array element for `mcpm-tools mods backup delete --json`.
        pub(crate) struct Item {
            backup: String,
            status: #[serde(rename_all = "snake_case")] enum {
                Deleted,
                Failed,
            },
            error: Option<error::json::Error>,
        }
    }

    impl JsonOutput for Item {}
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::Item>;

    fn to_json(&self) -> Self::Spec {
        self.items.iter().map(Entry::to_json_item).collect()
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        for (index, item) in self.items.iter().enumerate() {
            item.write_console(out, mode, index == 0)?;
        }
        Ok(())
    }
}
