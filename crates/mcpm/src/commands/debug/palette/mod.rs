//! Palette mode selection; raw output intentionally has no content.

use std::io;

use anyhow::{Context, Result};
use clap::Args;
use kacco_rich::rich;

use crate::{help::Help, terminal};

mod output;
mod tui;

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Palette",
        &rich!(
            "
            - Displays 8 ordinary colors, 8 bright colors, and the default foreground in Normal, Bold, and Dim styles.
            - Colors follow the active terminal palette; `NO_COLOR` disables colors.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [TUI](primary) (terminal default): interactive scrollable preview with `crossterm` color names (`Up`/`Down`/`j`/`k`, `PageUp`/`PageDown`, `Home`/`End`, `q`/`Esc`).
            - [Console](primary) (`--no-ui`): prints `owo-colors` expressions with the same samples.
            - [Raw](primary) (`--raw` or redirected stdout): produces no output.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct PaletteArgs {
    /// Print the palette to the console instead of opening the interactive TUI.
    #[arg(short = 'N', long)]
    no_ui: bool,
}

pub(super) fn run(args: PaletteArgs) -> Result<()> {
    if terminal::is_raw() || !terminal::stdout_is_tty() {
        return Ok(());
    }
    if !args.no_ui && terminal::stderr_is_tty() {
        tui::run().context("failed to display the palette TUI")
    } else {
        output::write(&mut io::stdout().lock()).context("failed to write the console palette")
    }
}
