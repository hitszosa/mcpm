//! Output contract for `debug palette` (`TUI`, `Console`, and `JSON`).

use std::io::{self, Write};

use crate::{
    display::{console::ConsoleWriter, style::OutputStyle},
    output::{self, ConsoleMode, ModeSpec, ToConsole, ToJson},
    terminal,
    theme::{self, Color},
};

/// Supported output modes for `debug palette` (`TUI` on TTY, `Console` on non-TTY, explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::tui_console_json();

/// Single canonical palette entry (ANSI index `0..=16`).
#[derive(Debug, Clone)]
pub(crate) struct PaletteColor {
    pub(crate) index: u8,
    pub(crate) color: Color,
    pub(crate) console_name: &'static str,
    pub(crate) owo_method: String,
    pub(crate) tui_name: &'static str,
    pub(crate) progress_name: Option<&'static str>,
    pub(crate) bright: bool,
    pub(crate) is_default: bool,
}

/// Semantic role color mapping for a Console or TUI palette.
#[derive(Debug, Clone)]
pub(crate) struct RoleColors {
    pub(crate) primary: &'static str,
    pub(crate) secondary: &'static str,
    pub(crate) important: &'static str,
    pub(crate) normal: &'static str,
    pub(crate) muted: &'static str,
    pub(crate) warning: &'static str,
    pub(crate) success: &'static str,
    pub(crate) danger: &'static str,
    pub(crate) selection_bg: Option<String>,
}

/// Active theme role snapshot.
#[derive(Debug, Clone)]
pub(crate) struct ActiveTheme {
    pub(crate) console_scheme: String,
    pub(crate) tui_scheme: String,
    pub(crate) console_roles: RoleColors,
    pub(crate) tui_roles: RoleColors,
}

/// Unified non-interactive output model for `debug palette` (`Console` and `JSON`).
#[derive(Debug, Clone)]
pub(crate) struct Output {
    pub(crate) no_color: bool,
    pub(crate) stdout_color_enabled: bool,
    pub(crate) stderr_color_enabled: bool,
    pub(crate) terminal_light_background: Option<bool>,
    pub(crate) colors: Vec<PaletteColor>,
    pub(crate) active_theme: ActiveTheme,
}

impl Output {
    /// Captures live color capability flags, all 17 canonical palette colors, and active theme roles.
    ///
    /// Note: [`terminal::light_background`] obeys [`output::color_probe_allowed`], so under `--json`
    /// OSC probing is suppressed and `terminal_light_background` is always `None`.
    pub(crate) fn capture() -> Self {
        let light = terminal::light_background();
        let use_light = light.unwrap_or(false);
        let current = theme::get();
        let selected = current.config.selected_palettes();
        let console_scheme = selected[usize::from(use_light)].clone();
        let tui_scheme = selected[2 + usize::from(use_light)].clone();
        let console_palette = current.config.palette_for(false, use_light);
        let tui_palette = current.config.palette_for(true, use_light);

        let console_roles = RoleColors {
            primary: console_palette.primary.tui_name(),
            secondary: console_palette.secondary.tui_name(),
            important: console_palette.important.tui_name(),
            normal: console_palette.normal.tui_name(),
            muted: console_palette.muted.tui_name(),
            warning: console_palette.warning.tui_name(),
            success: console_palette.success.tui_name(),
            danger: console_palette.danger.tui_name(),
            selection_bg: None,
        };
        let tui_roles = RoleColors {
            primary: tui_palette.primary.tui_name(),
            secondary: tui_palette.secondary.tui_name(),
            important: tui_palette.important.tui_name(),
            normal: tui_palette.normal.tui_name(),
            muted: tui_palette.muted.tui_name(),
            warning: tui_palette.warning.tui_name(),
            success: tui_palette.success.tui_name(),
            danger: tui_palette.danger.tui_name(),
            selection_bg: tui_palette
                .selection_bg
                .map(|rgb| format!("#{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b)),
        };

        let colors = canonical_colors();

        Self {
            no_color: std::env::var_os("NO_COLOR").is_some(),
            stdout_color_enabled: output::stdout_color_enabled(),
            stderr_color_enabled: output::stderr_color_enabled(),
            terminal_light_background: light,
            colors,
            active_theme: ActiveTheme {
                console_scheme,
                tui_scheme,
                console_roles,
                tui_roles,
            },
        }
    }
}

/// Returns the 17 canonical palette colors in ANSI index order `0..=16`.
pub(crate) fn canonical_colors() -> Vec<PaletteColor> {
    Color::CONSOLE
        .iter()
        .enumerate()
        .map(|(idx, &console_name)| {
            let color = Color::parse(console_name).expect("canonical console color name");
            let progress = color.progress();
            PaletteColor {
                index: idx as u8,
                color,
                console_name,
                owo_method: format!(".{console_name}()"),
                tui_name: color.tui_name(),
                progress_name: (!progress.is_empty()).then_some(progress),
                bright: (8..=15).contains(&idx),
                is_default: idx == 16,
            }
        })
        .collect()
}

/// Stable JSON wire specifications for `debug palette --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `debug palette --json`.
        pub(crate) struct Palette {
            no_color: bool,
            stdout_color_enabled: bool,
            stderr_color_enabled: bool,
            terminal_light_background: Option<bool>,
            styles: [String],
            colors: [PaletteColor {
                index: u8,
                console_name: String,
                owo_method: String,
                tui_name: String,
                progress_name: Option<String>,
                bright: bool,
                is_default: bool,
            }],
            active_theme: {
                console_scheme: String,
                tui_scheme: String,
                console_roles: {
                    primary: String,
                    secondary: String,
                    important: String,
                    normal: String,
                    muted: String,
                    warning: String,
                    success: String,
                    danger: String,
                },
                tui_roles: {
                    primary: String,
                    secondary: String,
                    important: String,
                    normal: String,
                    muted: String,
                    warning: String,
                    success: String,
                    danger: String,
                    selection_bg: Option<String>,
                },
            },
        }
    }

    impl JsonOutput for Palette {}
}

impl ToJson for Output {
    type Spec = json::Palette;

    fn to_json(&self) -> Self::Spec {
        use json::palette::{
            ActiveTheme as ActiveThemeJson, PaletteColor as PaletteColorJson,
            active_theme::{ConsoleRoles, TuiRoles},
        };

        json::Palette {
            no_color: self.no_color,
            stdout_color_enabled: self.stdout_color_enabled,
            stderr_color_enabled: self.stderr_color_enabled,
            terminal_light_background: self.terminal_light_background,
            styles: vec!["normal".to_owned(), "bold".to_owned(), "dim".to_owned()],
            colors: self
                .colors
                .iter()
                .map(|entry| PaletteColorJson {
                    index: entry.index,
                    console_name: entry.console_name.to_owned(),
                    owo_method: entry.owo_method.clone(),
                    tui_name: entry.tui_name.to_owned(),
                    progress_name: entry.progress_name.map(str::to_owned),
                    bright: entry.bright,
                    is_default: entry.is_default,
                })
                .collect(),
            active_theme: ActiveThemeJson {
                console_scheme: self.active_theme.console_scheme.clone(),
                tui_scheme: self.active_theme.tui_scheme.clone(),
                console_roles: ConsoleRoles {
                    primary: self.active_theme.console_roles.primary.to_owned(),
                    secondary: self.active_theme.console_roles.secondary.to_owned(),
                    important: self.active_theme.console_roles.important.to_owned(),
                    normal: self.active_theme.console_roles.normal.to_owned(),
                    muted: self.active_theme.console_roles.muted.to_owned(),
                    warning: self.active_theme.console_roles.warning.to_owned(),
                    success: self.active_theme.console_roles.success.to_owned(),
                    danger: self.active_theme.console_roles.danger.to_owned(),
                },
                tui_roles: TuiRoles {
                    primary: self.active_theme.tui_roles.primary.to_owned(),
                    secondary: self.active_theme.tui_roles.secondary.to_owned(),
                    important: self.active_theme.tui_roles.important.to_owned(),
                    normal: self.active_theme.tui_roles.normal.to_owned(),
                    muted: self.active_theme.tui_roles.muted.to_owned(),
                    warning: self.active_theme.tui_roles.warning.to_owned(),
                    success: self.active_theme.tui_roles.success.to_owned(),
                    danger: self.active_theme.tui_roles.danger.to_owned(),
                    selection_bg: self.active_theme.tui_roles.selection_bg.clone(),
                },
            },
        }
    }
}

impl ToConsole for Output {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Plain => self.write_plain(out),
            ConsoleMode::Interactive => self.write_interactive(out),
        }
    }
}

impl Output {
    fn write_plain(&self, out: &mut impl Write) -> io::Result<()> {
        let light_label = match self.terminal_light_background {
            Some(true) => "light",
            Some(false) => "dark",
            None => "unknown",
        };
        writeln!(out, "mcpm palette (plain)")?;
        writeln!(
            out,
            "color_status: no_color={} stdout_color={} stderr_color={} light_background={}",
            self.no_color, self.stdout_color_enabled, self.stderr_color_enabled, light_label,
        )?;
        writeln!(out, "styles: normal, bold, dim")?;
        writeln!(out)?;
        writeln!(out, "colors:")?;
        for entry in &self.colors {
            let progress = entry.progress_name.unwrap_or("-");
            writeln!(
                out,
                "  [{:02}] console={:<14} owo={:<17} tui={:<11} progress={}",
                entry.index, entry.console_name, entry.owo_method, entry.tui_name, progress,
            )?;
        }
        writeln!(out)?;
        writeln!(out, "active_theme:")?;
        let cr = &self.active_theme.console_roles;
        writeln!(
            out,
            "  console_scheme: {} (primary={}, secondary={}, important={}, normal={}, muted={}, warning={}, success={}, danger={})",
            self.active_theme.console_scheme,
            cr.primary,
            cr.secondary,
            cr.important,
            cr.normal,
            cr.muted,
            cr.warning,
            cr.success,
            cr.danger,
        )?;
        let tr = &self.active_theme.tui_roles;
        let selection_bg = tr.selection_bg.as_deref().unwrap_or("none");
        writeln!(
            out,
            "  tui_scheme: {} (primary={}, secondary={}, important={}, normal={}, muted={}, warning={}, success={}, danger={}, selection_bg={})",
            self.active_theme.tui_scheme,
            tr.primary,
            tr.secondary,
            tr.important,
            tr.normal,
            tr.muted,
            tr.warning,
            tr.success,
            tr.danger,
            selection_bg,
        )?;
        Ok(())
    }

    fn write_interactive(&self, out: &mut impl Write) -> io::Result<()> {
        let mut console = ConsoleWriter::new(out);
        let policy = OutputStyle::new();
        writeln!(console, "mcpm palette · owo-colors · Normal / Bold / Dim")?;
        writeln!(
            console,
            "8 ordinary colors + 8 bright colors + default foreground"
        )?;
        for entry in &self.colors {
            writeln!(console)?;
            let style = entry.color.console();
            let mut sub = console.subwriter();
            for (suffix, styled) in [
                ("", style),
                (".bold()", style.bold()),
                (".dimmed()", style.dimmed()),
            ] {
                writeln!(
                    sub,
                    "{}",
                    policy.paint(format!("{}{}", entry.owo_method, suffix), styled)
                )?;
            }
        }
        writeln!(console)?;
        writeln!(console, "{}", policy.primary("Active Theme Roles"))?;
        let mut sub = console.subwriter();
        writeln!(
            sub,
            "Console ({}): {} {} {} {} {} {} {} {}",
            self.active_theme.console_scheme,
            policy.primary(format!("primary={}", self.active_theme.console_roles.primary)),
            policy.secondary(format!(
                "secondary={}",
                self.active_theme.console_roles.secondary
            )),
            policy.important(format!(
                "important={}",
                self.active_theme.console_roles.important
            )),
            policy.normal(format!("normal={}", self.active_theme.console_roles.normal)),
            policy.muted(format!("muted={}", self.active_theme.console_roles.muted)),
            policy.warning(format!(
                "warning={}",
                self.active_theme.console_roles.warning
            )),
            policy.success(format!(
                "success={}",
                self.active_theme.console_roles.success
            )),
            policy.danger(format!("danger={}", self.active_theme.console_roles.danger)),
        )?;
        let tr = &self.active_theme.tui_roles;
        let selection_bg = tr.selection_bg.as_deref().unwrap_or("none");
        writeln!(
            sub,
            "TUI ({}): primary={} secondary={} important={} normal={} muted={} warning={} success={} danger={} selection_bg={}",
            self.active_theme.tui_scheme,
            tr.primary,
            tr.secondary,
            tr.important,
            tr.normal,
            tr.muted,
            tr.warning,
            tr.success,
            tr.danger,
            selection_bg,
        )?;
        Ok(())
    }
}
