//! Output contract and Console/JSON renderers for `mcpm stash delete`.

use std::io::{self, Write};

use kacco::operations::server::stash::{Selector, StashSnapshot};

use crate::{
    display::console::ConsoleWriter,
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

use super::shared;

/// Supported output modes for `mcpm stash delete` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// One per-target deletion outcome of `mcpm stash delete`.
pub(crate) struct Item {
    pub(crate) selector: Selector,
    pub(crate) outcome: Result<StashSnapshot, anyhow::Error>,
}

/// Unified non-interactive output model for `mcpm stash delete` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) items: &'a [Item],
}

/// Stable JSON wire specification for `mcpm stash delete --json`.
pub(crate) mod json {
    /// One JSON Array item emitted by `mcpm stash delete --json`.
    pub(crate) type DeleteItem = crate::output::server::stash::shared::json::BatchItem;
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::DeleteItem>;

    fn to_json(&self) -> Self::Spec {
        self.items
            .iter()
            .map(|item| match &item.outcome {
                Ok(stash) => shared::json::BatchItem::ok(
                    &item.selector,
                    shared::json::batch_item::Status::Deleted,
                    stash,
                ),
                Err(error) => shared::json::BatchItem::failed(&item.selector, error),
            })
            .collect()
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        let mut deleted = 0usize;
        let mut failed = 0usize;
        for item in self.items {
            if item.outcome.is_ok() {
                deleted += 1;
            } else {
                failed += 1;
            }
            shared::write_batch_item_console(
                out,
                mode,
                "delete",
                "deleted",
                &item.selector,
                &item.outcome,
            )?;
        }
        let style = mode.style();
        let mut console = ConsoleWriter::new(out);
        let total = self.items.len();
        let summary = format!("total={total} deleted={deleted} failed={failed}");
        writeln!(console, "Summary: {}", style.muted(summary))
    }
}
