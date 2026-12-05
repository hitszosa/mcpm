//! Shared frontend theme semantics, independent of commands and backend operations.

use std::sync::{Arc, OnceLock, RwLock};

use clap::builder::styling::{Style as ClapStyle, Styles};
use crossterm::style::{Attribute, ContentStyle};
use owo_colors::Style;

use kacco_rich::Role;

use crate::terminal;

mod color;
pub(crate) mod config;
pub(crate) mod widgets;
pub(crate) use color::{Color, RgbColor};

static THEME: OnceLock<RwLock<Arc<Theme>>> = OnceLock::new();

fn slot() -> &'static RwLock<Arc<Theme>> {
    THEME.get_or_init(|| {
        RwLock::new(Arc::new(Theme {
            config: config::Config::defaults(),
        }))
    })
}

#[derive(Clone, Debug)]
pub(crate) struct Theme {
    pub(crate) config: config::Config,
}

impl Theme {
    pub(crate) fn console(&self, role: Role) -> Style {
        let palette = self.config.palette(false);
        match role {
            Role::Primary => palette.primary.console().bold(),
            Role::Code => palette.primary.console(),
            Role::Secondary => palette.secondary.console(),
            Role::Important => palette.important.console().bold(),
            Role::Normal => palette.normal.console(),
            Role::Muted => palette.muted.console().dimmed(),
            Role::Warning => palette.warning.console().bold(),
            Role::Success => palette.success.console().bold(),
            Role::Danger => palette.danger.console().bold(),
        }
    }

    pub(crate) fn tui(&self, role: Role, enabled: bool) -> ContentStyle {
        let mut style = ContentStyle::new();
        if !enabled {
            return style;
        }
        let palette = self.config.palette(true);
        style.foreground_color = Some(match role {
            Role::Primary | Role::Code => palette.primary.tui(),
            Role::Secondary => palette.secondary.tui(),
            Role::Important => palette.important.tui(),
            Role::Normal => palette.normal.tui(),
            Role::Muted => palette.muted.tui(),
            Role::Warning => palette.warning.tui(),
            Role::Success => palette.success.tui(),
            Role::Danger => palette.danger.tui(),
        });
        if matches!(
            role,
            Role::Primary | Role::Important | Role::Warning | Role::Success | Role::Danger
        ) {
            style.attributes.set(Attribute::Bold);
        }
        if matches!(role, Role::Muted) {
            style.attributes.set(Attribute::Dim);
        }
        style
    }

    pub(crate) fn loader(&self, id: &str) -> Style {
        self.config
            .loader_color(false, id)
            .map_or_else(|| self.console(Role::Secondary), Color::console)
    }

    pub(crate) fn source(&self, id: &str) -> Style {
        self.config
            .source_color(false, id)
            .map_or_else(|| self.console(Role::Secondary), Color::console)
    }

    pub(crate) fn tui_loader(&self, id: &str, enabled: bool) -> ContentStyle {
        let mut style = self.tui(Role::Secondary, enabled);
        if enabled && let Some(color) = self.config.loader_color(true, id) {
            style.foreground_color = Some(color.tui());
        }
        style
    }

    /// Clap styling counterpart of [`Self::console`], preserving the exact semantic role mapping.
    pub(crate) fn clap_role(&self, role: Role) -> ClapStyle {
        let palette = self.config.palette(false);
        let fg = |color: Color| ClapStyle::new().fg_color(color.clap());
        match role {
            Role::Primary => fg(palette.primary).bold(),
            Role::Code => fg(palette.primary),
            Role::Secondary => fg(palette.secondary),
            Role::Important => fg(palette.important).bold(),
            Role::Normal => fg(palette.normal),
            Role::Muted => fg(palette.muted).dimmed(),
            Role::Warning => fg(palette.warning).bold(),
            Role::Success => fg(palette.success).bold(),
            Role::Danger => fg(palette.danger).bold(),
        }
    }

    /// Theme-matched Clap help and error styles.
    pub(crate) fn clap_styles(&self) -> Styles {
        let header = self.clap_role(Role::Primary).underline();
        Styles::styled()
            .header(header)
            .usage(header)
            .literal(self.clap_role(Role::Code))
            .placeholder(self.clap_role(Role::Secondary))
            .valid(self.clap_role(Role::Success))
            .invalid(self.clap_role(Role::Warning))
            .error(self.clap_role(Role::Danger))
    }
}

/// Best-effort read-only theme load before CLI parsing so `--help` uses configured colors
/// without locking out [`init`] after v1→v2 config migration.
pub(crate) fn preload() {
    if let Ok(config) = config::directory().and_then(|dir| config::Config::load(&dir)) {
        *slot().write().expect("theme lock poisoned") = Arc::new(Theme { config });
    }
}

/// Authoritative theme load after config initialization and migration.
pub(crate) fn init() -> anyhow::Result<()> {
    let dir = config::directory()?;
    let config = config::Config::load(&dir)?;
    *slot().write().expect("theme lock poisoned") = Arc::new(Theme { config });
    Ok(())
}

pub(crate) fn get() -> Arc<Theme> {
    Arc::clone(&slot().read().expect("theme lock poisoned"))
}

pub(crate) fn console(role: Role) -> Style {
    get().console(role)
}

pub(crate) fn tui(role: Role) -> ContentStyle {
    get().tui(role, terminal::stderr_color_enabled())
}

pub(crate) fn clap_role(role: Role) -> ClapStyle {
    get().clap_role(role)
}

/// Apply the configured primary color only to progress widgets on stderr.
pub(crate) fn progress_template(template: &str) -> String {
    let color = if terminal::stderr_color_enabled() {
        get().config.palette(false).primary.progress()
    } else {
        ""
    };
    if color.is_empty() {
        return template.to_owned();
    }
    template
        .replace("{wide_bar}", &format!("{{wide_bar:.{color}}}"))
        .replace("{spinner}", &format!("{{spinner:.{color}}}"))
}
