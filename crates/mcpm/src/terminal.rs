//! Low-level hardware terminal capability probes (TTY attachment, dumb terminal, light/dark background).
//!
//! Business output format state and policies live in [`crate::output`].

use std::io::{self, IsTerminal};
use std::sync::OnceLock;

static LIGHT: OnceLock<Option<bool>> = OnceLock::new();

pub(crate) fn stdout_is_terminal() -> bool {
    io::stdout().is_terminal()
}

pub(crate) fn stderr_is_terminal() -> bool {
    io::stderr().is_terminal()
}

pub(crate) fn stdin_is_terminal() -> bool {
    io::stdin().is_terminal()
}

pub(crate) fn is_dumb() -> bool {
    console::is_dumb()
}

/// Probes terminal light/dark background lazily at most once when [`crate::output::color_probe_allowed`]
/// permits OSC queries. Returns `None` when probing is disallowed or unsupported.
pub(crate) fn light_background() -> Option<bool> {
    if !crate::output::color_probe_allowed() {
        return None;
    }
    *LIGHT.get_or_init(|| {
        terminal_colorsaurus::theme_mode(Default::default())
            .ok()
            .map(|mode| mode == terminal_colorsaurus::ThemeMode::Light)
    })
}
