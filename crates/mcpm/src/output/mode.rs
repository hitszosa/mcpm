//! Process-wide four-state output format declarations, startup notice gating, and resolution.

use std::{
    ffi::OsString,
    fmt,
    str::FromStr,
    sync::{Mutex, RwLock},
};

use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::terminal;

/// Unified Clap help heading for global output format, TSV header/column, and presentation options.
pub(crate) const OUTPUT_OPTIONS_HEADING: &str = "Output options";

/// Canonical lowercase wire label for backend enums serialized into JSON or TSV output.
///
/// Each domain module implements this trait for the backend enums it owns, keeping wire spellings
/// under a single frontend source of truth without ad-hoc conversion functions.
pub(crate) trait StableLabel {
    fn stable_label(&self) -> &'static str;
}

/// Global output format shared across all `mcpm` executables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum OutputFormat {
    Tui,
    Console,
    Tsv,
    Json,
}

impl OutputFormat {
    /// Canonical lowercase CLI and config spelling.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Tui => "tui",
            Self::Console => "console",
            Self::Tsv => "tsv",
            Self::Json => "json",
        }
    }
}

impl fmt::Display for OutputFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for OutputFormat {
    type Err = UsageError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "tui" => Ok(Self::Tui),
            "console" => Ok(Self::Console),
            "tsv" => Ok(Self::Tsv),
            "json" => Ok(Self::Json),
            _ => Err(UsageError::InvalidEnvFormat {
                value: value.to_owned(),
            }),
        }
    }
}

/// Optional non-TTY default preference configured under `[output]` in `frontend/cli.toml`.
///
/// Applies ONLY when `spec.default_non_tty == OutputFormat::Tsv` and `spec.supports(candidate)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum NonTtyFormat {
    Console,
    Tsv,
    Json,
}

impl From<NonTtyFormat> for OutputFormat {
    fn from(value: NonTtyFormat) -> Self {
        match value {
            NonTtyFormat::Console => Self::Console,
            NonTtyFormat::Tsv => Self::Tsv,
            NonTtyFormat::Json => Self::Json,
        }
    }
}

/// Per-command declaration of supported output formats and TTY / non-TTY defaults.
///
/// Prefer the `const fn` constructors (`console_json`, `tui_console_json`, `table`, `tui_table`),
/// which enforce the two global invariants structurally:
/// 1. `default_non_tty` is NEVER `OutputFormat::Json`.
/// 2. `supports(Tsv)` <=> `default_non_tty == Tsv`; otherwise `default_non_tty == Console`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ModeSpec {
    supported: &'static [OutputFormat],
    default_tty: OutputFormat,
    default_non_tty: OutputFormat,
}

impl ModeSpec {
    /// `[Console, Json]` — TTY=`Console`, non-TTY=`Console`.
    pub(crate) const fn console_json() -> Self {
        Self {
            supported: &[OutputFormat::Console, OutputFormat::Json],
            default_tty: OutputFormat::Console,
            default_non_tty: OutputFormat::Console,
        }
    }

    /// `[Tui, Console, Json]` — TTY=`Tui`, non-TTY=`Console`.
    pub(crate) const fn tui_console_json() -> Self {
        Self {
            supported: &[OutputFormat::Tui, OutputFormat::Console, OutputFormat::Json],
            default_tty: OutputFormat::Tui,
            default_non_tty: OutputFormat::Console,
        }
    }

    /// `[Console, Tsv, Json]` — TTY=`Console`, non-TTY=`Tsv`.
    pub(crate) const fn table() -> Self {
        Self {
            supported: &[OutputFormat::Console, OutputFormat::Tsv, OutputFormat::Json],
            default_tty: OutputFormat::Console,
            default_non_tty: OutputFormat::Tsv,
        }
    }

    /// `[Tui, Console, Tsv, Json]` — TTY=`Tui`, non-TTY=`Tsv`.
    pub(crate) const fn tui_table() -> Self {
        Self {
            supported: &[
                OutputFormat::Tui,
                OutputFormat::Console,
                OutputFormat::Tsv,
                OutputFormat::Json,
            ],
            default_tty: OutputFormat::Tui,
            default_non_tty: OutputFormat::Tsv,
        }
    }

    /// Overrides TTY default to `Console` while keeping `supported` (including `Tui`) and
    /// `default_non_tty` unchanged (e.g. `mods source search/files --columns`).
    pub(crate) const fn with_console_tty_default(mut self) -> Self {
        self.default_tty = OutputFormat::Console;
        self
    }

    pub(crate) const fn supports(self, format: OutputFormat) -> bool {
        let mut i = 0;
        while i < self.supported.len() {
            if self.supported[i] as u8 == format as u8 {
                return true;
            }
            i += 1;
        }
        false
    }

    #[cfg(test)]
    pub(crate) const fn default_tty(self) -> OutputFormat {
        self.default_tty
    }

    #[cfg(test)]
    pub(crate) const fn default_non_tty(self) -> OutputFormat {
        self.default_non_tty
    }
}

/// CLI argument or output-mode usage error mapped to process exit code `2`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub(crate) enum UsageError {
    #[error("invalid MCPM_FORMAT value {value:?} (expected one of: tui, console, tsv, json)")]
    InvalidEnvFormat { value: String },
    #[error(
        "command '{command}' does not support output format '{format}' (supported: {supported})"
    )]
    UnsupportedFormat {
        command: String,
        format: OutputFormat,
        supported: String,
    },
    #[error(
        "output format 'tui' requires an interactive terminal (stdout and stderr must be TTYs and TERM must not be dumb)"
    )]
    TuiRequiresTerminal,
    #[error("{0}")]
    InvalidArgument(String),
}

/// Interactive cancellation (`Ctrl+C` / EOF) mapped to POSIX interrupt exit code `130`.
#[derive(Debug, Error)]
#[error("{0}")]
pub(crate) struct InterruptedError(pub(crate) &'static str);

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct OutputState {
    pub(super) requested: Option<OutputFormat>,
    pub(super) non_tty_preference: Option<NonTtyFormat>,
    pub(super) effective: Option<OutputFormat>,
}

impl OutputState {
    pub(super) const fn effective_or_fallback(self) -> OutputFormat {
        if let Some(effective) = self.effective {
            effective
        } else if let Some(requested) = self.requested {
            requested
        } else {
            OutputFormat::Console
        }
    }

    pub(super) const fn is_json_mode(self) -> bool {
        match self.effective {
            Some(effective) => matches!(effective, OutputFormat::Json),
            None => matches!(self.requested, Some(OutputFormat::Json)),
        }
    }
}

static STATE: RwLock<OutputState> = RwLock::new(OutputState {
    requested: None,
    non_tty_preference: None,
    effective: None,
});

static STARTUP_NOTICE: Mutex<Option<fn()>> = Mutex::new(None);

pub(super) fn snapshot() -> OutputState {
    *STATE.read().unwrap_or_else(|error| error.into_inner())
}

/// Arms a one-shot startup notice callback so it fires only after [`resolve`] latches
/// the command's effective format (preserving `stderr` JSON purity for implicit JSON modes).
pub(crate) fn arm_startup_notices(emit: fn()) {
    *STARTUP_NOTICE
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = Some(emit);
}

/// Emits any armed startup notice once, suppressing plain-text stderr output in JSON mode.
pub(crate) fn emit_startup_notices() {
    let Some(emit) = STARTUP_NOTICE
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()
    else {
        return;
    };
    if is_json_mode() {
        tracing::warn!(
            "This is not an official mcpm release build; stderr warning banner suppressed in JSON mode."
        );
    } else {
        emit();
    }
}

/// Pre-scans raw argv (stopping at `--`) and `MCPM_FORMAT` before Clap runs so early parse errors
/// and color probing know whether JSON or TSV mode was requested.
pub(crate) fn pre_scan_early(args: &[OsString]) -> Option<OutputFormat> {
    let env_raw = std::env::var_os("MCPM_FORMAT").map(|v| v.to_string_lossy().into_owned());
    pre_scan_early_with(args, env_raw.as_deref())
}

fn pre_scan_early_with(args: &[OsString], env_format: Option<&str>) -> Option<OutputFormat> {
    let mut cli_requested = None;
    let mut iter = args.iter().skip(1);
    while let Some(raw) = iter.next() {
        let Some(arg) = raw.to_str() else {
            continue;
        };
        if arg == "--" {
            break;
        }
        match arg {
            "--tui" => cli_requested = Some(OutputFormat::Tui),
            "--console" => cli_requested = Some(OutputFormat::Console),
            "--tsv" => cli_requested = Some(OutputFormat::Tsv),
            "--json" => cli_requested = Some(OutputFormat::Json),
            "--format" => {
                if let Some(value) = iter.next().and_then(|value| value.to_str())
                    && let Ok(parsed) = value.parse::<OutputFormat>()
                {
                    cli_requested = Some(parsed);
                }
            }
            _ => {
                if let Some(value) = arg.strip_prefix("--format=")
                    && let Ok(parsed) = value.parse::<OutputFormat>()
                {
                    cli_requested = Some(parsed);
                }
            }
        }
    }
    if cli_requested.is_some() {
        return cli_requested;
    }
    parse_env_format(env_format).ok().flatten()
}

/// Records the pre-scanned format before Clap runs and before theme/color initialization.
pub(crate) fn init_early(requested: Option<OutputFormat>) {
    let mut state = STATE.write().unwrap_or_else(|error| error.into_inner());
    state.requested = requested;
    state.effective = None;
}

/// Finalizes the explicit format request after Clap succeeds (CLI flag > `MCPM_FORMAT`).
///
/// Returns [`UsageError::InvalidEnvFormat`] when no CLI flag was passed and `MCPM_FORMAT` is set
/// to an unrecognized non-empty value.
pub(crate) fn init_requested(
    cli_format: Option<OutputFormat>,
) -> Result<Option<OutputFormat>, UsageError> {
    let env_raw = std::env::var_os("MCPM_FORMAT").map(|v| v.to_string_lossy().into_owned());
    let requested = resolve_requested(cli_format, env_raw.as_deref())?;
    let mut state = STATE.write().unwrap_or_else(|error| error.into_inner());
    state.requested = requested;
    Ok(requested)
}

/// Installs the optional `[output] non_tty_format` preference loaded from `frontend/cli.toml`.
pub(crate) fn set_non_tty_preference(preference: Option<NonTtyFormat>) {
    let mut state = STATE.write().unwrap_or_else(|error| error.into_inner());
    state.non_tty_preference = preference;
}

/// Resolves and latches the effective [`OutputFormat`] for the active command.
pub(crate) fn resolve(command_name: &str, spec: ModeSpec) -> Result<OutputFormat, UsageError> {
    resolve_inner(command_name, spec, true)
}

/// Resolves and latches the effective [`OutputFormat`] for interactive TUI commands that also
/// require `stdin` to be attached to a terminal (e.g. `status -d`).
pub(crate) fn resolve_with_stdin_tui(
    command_name: &str,
    spec: ModeSpec,
) -> Result<OutputFormat, UsageError> {
    resolve_inner(command_name, spec, terminal::stdin_is_terminal())
}

fn resolve_inner(
    command_name: &str,
    spec: ModeSpec,
    tui_stdin_ok: bool,
) -> Result<OutputFormat, UsageError> {
    let current = snapshot();
    let resolved = resolve_from_requested(
        command_name,
        spec,
        current.requested,
        current.non_tty_preference,
        terminal::stdout_is_terminal(),
        terminal::stderr_is_terminal(),
        tui_stdin_ok,
        terminal::is_dumb(),
    )?;
    {
        let mut state = STATE.write().unwrap_or_else(|error| error.into_inner());
        state.effective = Some(resolved);
    }
    emit_startup_notices();
    Ok(resolved)
}

// region: resolve_with

/// Pure inputs for [`resolve_with`], allowing deterministic tests without mutating process state.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct ResolveContext<'a> {
    pub(crate) cli_format: Option<OutputFormat>,
    pub(crate) env_format: Option<&'a str>,
    pub(crate) non_tty_preference: Option<NonTtyFormat>,
    pub(crate) stdout_is_tty: bool,
    pub(crate) stderr_is_tty: bool,
    /// `None` when TUI does not require stdin TTY; `Some(flag)` for `resolve_with_stdin_tui`.
    pub(crate) stdin_is_tty: Option<bool>,
    pub(crate) is_dumb: bool,
}

/// Pure four-level mode resolution implementing CLI > `MCPM_FORMAT` > `cli.toml` > TTY auto.
#[cfg(test)]
pub(crate) fn resolve_with(
    command_name: &str,
    spec: ModeSpec,
    ctx: ResolveContext<'_>,
) -> Result<(OutputFormat, Option<OutputFormat>), UsageError> {
    let requested = resolve_requested(ctx.cli_format, ctx.env_format)?;
    let effective = resolve_from_requested(
        command_name,
        spec,
        requested,
        ctx.non_tty_preference,
        ctx.stdout_is_tty,
        ctx.stderr_is_tty,
        ctx.stdin_is_tty.unwrap_or(true),
        ctx.is_dumb,
    )?;
    Ok((effective, requested))
}

// endregion

/// Whether JSON error/output purity is active (resolved `Json`, or early `requested == Some(Json)`).
pub(crate) fn is_json_mode() -> bool {
    snapshot().is_json_mode()
}

fn parse_env_format(env_format: Option<&str>) -> Result<Option<OutputFormat>, UsageError> {
    let Some(raw) = env_format else {
        return Ok(None);
    };
    if raw.trim().is_empty() {
        return Ok(None);
    }
    raw.parse::<OutputFormat>().map(Some)
}

fn resolve_requested(
    cli_format: Option<OutputFormat>,
    env_format: Option<&str>,
) -> Result<Option<OutputFormat>, UsageError> {
    if let Some(format) = cli_format {
        return Ok(Some(format));
    }
    parse_env_format(env_format)
}

#[allow(clippy::too_many_arguments)]
fn resolve_from_requested(
    command_name: &str,
    spec: ModeSpec,
    requested: Option<OutputFormat>,
    non_tty_preference: Option<NonTtyFormat>,
    stdout_is_tty: bool,
    stderr_is_tty: bool,
    tui_stdin_ok: bool,
    is_dumb: bool,
) -> Result<OutputFormat, UsageError> {
    if let Some(format) = requested {
        if !spec.supports(format) {
            return Err(UsageError::UnsupportedFormat {
                command: command_name.to_owned(),
                format,
                supported: format_supported_list(spec.supported),
            });
        }
        if format == OutputFormat::Tui
            && (!stdout_is_tty || !stderr_is_tty || !tui_stdin_ok || is_dumb)
        {
            return Err(UsageError::TuiRequiresTerminal);
        }
        return Ok(format);
    }

    if stdout_is_tty {
        if spec.default_tty == OutputFormat::Tui && (!stderr_is_tty || !tui_stdin_ok || is_dumb) {
            if spec.supports(OutputFormat::Console) {
                return Ok(OutputFormat::Console);
            }
            return Ok(spec.default_non_tty);
        }
        return Ok(spec.default_tty);
    }

    if spec.default_non_tty == OutputFormat::Tsv
        && let Some(preference) = non_tty_preference
    {
        let candidate = OutputFormat::from(preference);
        if spec.supports(candidate) {
            return Ok(candidate);
        }
    }
    Ok(spec.default_non_tty)
}

fn format_supported_list(supported: &[OutputFormat]) -> String {
    supported
        .iter()
        .map(|format| format.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_FOUR: ModeSpec = ModeSpec::tui_table();
    const CONSOLE_JSON: ModeSpec = ModeSpec::console_json();

    const TUI_CONSOLE_ONLY: ModeSpec = ModeSpec {
        supported: &[OutputFormat::Tui, OutputFormat::Console],
        default_tty: OutputFormat::Tui,
        default_non_tty: OutputFormat::Console,
    };

    #[test]
    fn mode_spec_four_level_priority_cli_toml_scope_and_hard_gates() {
        let (eff, req) = resolve_with(
            "mods list",
            ALL_FOUR,
            ResolveContext {
                cli_format: Some(OutputFormat::Console),
                env_format: Some("json"),
                non_tty_preference: Some(NonTtyFormat::Json),
                stdout_is_tty: false,
                stderr_is_tty: false,
                stdin_is_tty: None,
                is_dumb: false,
            },
        )
        .unwrap();
        assert_eq!(
            (eff, req),
            (OutputFormat::Console, Some(OutputFormat::Console))
        );

        let (eff, req) = resolve_with(
            "mods list",
            ALL_FOUR,
            ResolveContext {
                cli_format: None,
                env_format: Some("JSON"),
                non_tty_preference: Some(NonTtyFormat::Tsv),
                stdout_is_tty: true,
                stderr_is_tty: true,
                stdin_is_tty: None,
                is_dumb: false,
            },
        )
        .unwrap();
        assert_eq!((eff, req), (OutputFormat::Json, Some(OutputFormat::Json)));

        let err = resolve_with(
            "mods list",
            ALL_FOUR,
            ResolveContext {
                cli_format: None,
                env_format: Some("yaml"),
                non_tty_preference: None,
                stdout_is_tty: true,
                stderr_is_tty: true,
                stdin_is_tty: None,
                is_dumb: false,
            },
        )
        .unwrap_err();
        assert!(matches!(err, UsageError::InvalidEnvFormat { value } if value == "yaml"));

        // cli.toml non_tty_format applies only to table commands (default_non_tty == Tsv).
        for (pref, expected) in [
            (NonTtyFormat::Console, OutputFormat::Console),
            (NonTtyFormat::Tsv, OutputFormat::Tsv),
            (NonTtyFormat::Json, OutputFormat::Json),
        ] {
            let (eff, req) = resolve_with(
                "mods list",
                ALL_FOUR,
                ResolveContext {
                    cli_format: None,
                    env_format: None,
                    non_tty_preference: Some(pref),
                    stdout_is_tty: false,
                    stderr_is_tty: true,
                    stdin_is_tty: None,
                    is_dumb: false,
                },
            )
            .unwrap();
            assert_eq!((eff, req), (expected, None));

            let (console_eff, _) = resolve_with(
                "info",
                CONSOLE_JSON,
                ResolveContext {
                    cli_format: None,
                    env_format: None,
                    non_tty_preference: Some(pref),
                    stdout_is_tty: false,
                    stderr_is_tty: true,
                    stdin_is_tty: None,
                    is_dumb: false,
                },
            )
            .unwrap();
            assert_eq!(console_eff, OutputFormat::Console);
        }

        // Auto TTY degrades Tui to Console when stderr/stdin lacks TTY or TERM=dumb.
        for (stderr_is_tty, stdin_is_tty, is_dumb) in [
            (true, None, true),
            (false, None, false),
            (true, Some(false), false),
        ] {
            let (eff, _) = resolve_with(
                "status",
                ALL_FOUR,
                ResolveContext {
                    cli_format: None,
                    env_format: None,
                    non_tty_preference: None,
                    stdout_is_tty: true,
                    stderr_is_tty,
                    stdin_is_tty,
                    is_dumb,
                },
            )
            .unwrap();
            assert_eq!(eff, OutputFormat::Console);
        }

        // Explicit --tui without required TTYs or unsupported format fails with UsageError.
        for (stdout_is_tty, stderr_is_tty, stdin_is_tty, is_dumb) in [
            (false, true, None, false),
            (true, false, None, false),
            (true, true, Some(false), false),
            (true, true, None, true),
        ] {
            let err = resolve_with(
                "status",
                ALL_FOUR,
                ResolveContext {
                    cli_format: Some(OutputFormat::Tui),
                    env_format: None,
                    non_tty_preference: None,
                    stdout_is_tty,
                    stderr_is_tty,
                    stdin_is_tty,
                    is_dumb,
                },
            )
            .unwrap_err();
            assert_eq!(err, UsageError::TuiRequiresTerminal);
        }

        let err = resolve_with(
            "debug palette",
            TUI_CONSOLE_ONLY,
            ResolveContext {
                cli_format: Some(OutputFormat::Json),
                env_format: None,
                non_tty_preference: None,
                stdout_is_tty: true,
                stderr_is_tty: true,
                stdin_is_tty: None,
                is_dumb: false,
            },
        )
        .unwrap_err();
        assert_eq!(
            err,
            UsageError::UnsupportedFormat {
                command: "debug palette".into(),
                format: OutputFormat::Json,
                supported: "tui, console".into(),
            }
        );
    }

    #[test]
    fn pre_scan_early_respects_double_dash_and_env_precedence() {
        let os = |items: &[&str]| items.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(
            pre_scan_early_with(&os(&["mcpm", "--json", "--bad"]), None),
            Some(OutputFormat::Json)
        );
        assert_eq!(
            pre_scan_early_with(&os(&["mcpm", "--format=JSON", "status"]), None),
            Some(OutputFormat::Json)
        );
        assert_eq!(
            pre_scan_early_with(&os(&["mcpm", "--format", "tsv", "status"]), Some("json")),
            Some(OutputFormat::Tsv)
        );
        assert_eq!(
            pre_scan_early_with(&os(&["mcpm", "exec", "--", "--json"]), None),
            None
        );
        assert_eq!(
            pre_scan_early_with(&os(&["mcpm", "status"]), Some("json")),
            Some(OutputFormat::Json)
        );
        assert_eq!(
            pre_scan_early_with(&os(&["mcpm", "--console", "status"]), Some("json")),
            Some(OutputFormat::Console)
        );
    }
}
