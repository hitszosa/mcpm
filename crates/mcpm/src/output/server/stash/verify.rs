//! Output contract and Console/JSON renderers for `mcpm stash verify`.

use std::io::{self, Write};

use kacco::operations::server::stash::{Selector, StashSnapshot};

use crate::{
    display::console::ConsoleWriter,
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

use super::shared;

/// Supported output modes for `mcpm stash verify` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// One per-target verification outcome of `mcpm stash verify`.
pub(crate) struct Item {
    pub(crate) selector: Selector,
    pub(crate) outcome: Result<StashSnapshot, anyhow::Error>,
}

/// Unified non-interactive output model for `mcpm stash verify` (`Console` and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) head_error: Option<&'a anyhow::Error>,
    pub(crate) items: &'a [Item],
}

/// Stable JSON wire specification for `mcpm stash verify --json`.
pub(crate) mod json {
    /// One JSON Array item emitted by `mcpm stash verify --json`.
    pub(crate) type VerifyItem = crate::output::server::stash::shared::json::BatchItem;
}

impl ToJson for Output<'_> {
    type Spec = Vec<json::VerifyItem>;

    fn to_json(&self) -> Self::Spec {
        let mut items = Vec::with_capacity(self.items.len() + usize::from(self.head_error.is_some()));
        if let Some(head_error) = self.head_error {
            items.push(shared::json::BatchItem::head_failed(head_error));
        }
        for item in self.items {
            items.push(match &item.outcome {
                Ok(stash) => shared::json::BatchItem::ok(
                    &item.selector,
                    shared::json::batch_item::Status::Valid,
                    stash,
                ),
                Err(error) => shared::json::BatchItem::failed(&item.selector, error),
            });
        }
        items
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        write_head_console(out, mode, self.head_error)?;
        let mut passed = 0usize;
        let mut failed = 0usize;
        for item in self.items {
            if item.outcome.is_ok() {
                passed += 1;
            } else {
                failed += 1;
            }
            write_item_console(out, mode, item)?;
        }
        write_summary_console(
            out,
            mode,
            self.items.len(),
            passed,
            failed,
            self.head_error.is_some(),
        )
    }
}

/// Renders the `HEAD` health line (and failure details when corrupted) for streaming or batch Console output.
pub(crate) fn write_head_console(
    out: &mut impl Write,
    mode: ConsoleMode,
    head_error: Option<&anyhow::Error>,
) -> io::Result<()> {
    let style = mode.style();
    let mut console = ConsoleWriter::new(out);
    match head_error {
        Some(error) => {
            writeln!(console, "HEAD: {}", style.danger("failed"))?;
            let mut details = console.subwriter();
            shared::write_inline_error(&mut details, error, mode, &style)?;
        }
        None if mode == ConsoleMode::Plain => {
            writeln!(console, "HEAD: ok")?;
        }
        None => {}
    }
    Ok(())
}

/// Renders one verified target item for streaming or batch Console output.
pub(crate) fn write_item_console(
    out: &mut impl Write,
    mode: ConsoleMode,
    item: &Item,
) -> io::Result<()> {
    shared::write_batch_item_console(
        out,
        mode,
        "verify",
        "valid",
        &item.selector,
        &item.outcome,
    )
}

/// Renders the final verification summary line for streaming or batch Console output.
pub(crate) fn write_summary_console(
    out: &mut impl Write,
    mode: ConsoleMode,
    total: usize,
    passed: usize,
    failed: usize,
    head_failed: bool,
) -> io::Result<()> {
    let style = mode.style();
    let mut console = ConsoleWriter::new(out);
    let head = if head_failed { "failed" } else { "ok" };
    let summary = format!("total={total} passed={passed} failed={failed} head={head}");
    writeln!(console, "Summary: {}", style.muted(summary))
}
