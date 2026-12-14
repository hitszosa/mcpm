//! Palette preview mode selection (`TUI`, `Console`, and `JSON`).

use std::io::{self, Write};

use anyhow::{Context, Result};
use clap::Args;
use kacco_rich::rich;

use crate::{
    help::Help,
    output::{self, OutputFormat, debug::palette},
};

mod tui;

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Palette",
        &rich!(
            "
            - Displays 8 ordinary colors, 8 bright colors, and the default foreground in Normal, Bold, and Dim styles.
            - Reports active Console and TUI theme semantic role mappings.
            - Colors follow the active terminal palette; `NO_COLOR` disables colors.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [TUI](primary) (terminal default): interactive scrollable preview with `crossterm` color names (`Up`/`Down`/`j`/`k`, `PageUp`/`PageDown`, `Home`/`End`, `q`/`Esc`).
            - [Console](primary) (`--console` or redirected stdout): visual `owo-colors` samples on TTY, or plain ANSI-free color and theme diagnostic listing on redirected stdout.
            - [JSON](primary) (`--json`): structured color capability, 17-color table, and active theme role mapping object on stdout.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct PaletteArgs {}

pub(super) fn run(_args: PaletteArgs) -> Result<()> {
    let format = output::resolve("debug palette", palette::MODE)?;
    match format {
        OutputFormat::Tui => tui::run().context("failed to display the palette TUI"),
        OutputFormat::Console | OutputFormat::Json => {
            let model = palette::Output::capture();
            let mut stdout = io::stdout().lock();
            output::render_console_json(&mut stdout, &model, format)
                .context("failed to write the palette output")?;
            stdout.flush().context("failed to flush the palette output")
        }
        OutputFormat::Tsv => unreachable!("debug palette does not support tsv"),
    }
}
