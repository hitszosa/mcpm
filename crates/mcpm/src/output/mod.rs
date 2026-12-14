//! Structured frontend output subsystem: format resolution, orthogonal terminal policies,
//! unified non-interactive rendering traits (`ToConsole`, `ToTsv`, `ToJson`), and
//! domain-categorized shared contracts.

// Modules

pub(crate) mod cache;
pub(crate) mod client;
pub(crate) mod crash_report;
pub(crate) mod customize;
pub(crate) mod debug;
pub(crate) mod json;
pub(crate) mod mode;
pub(crate) mod mods;
pub(crate) mod node;
pub(crate) mod policy;
pub(crate) mod render;
pub(crate) mod server;
pub(crate) mod shared;
pub(crate) mod tsv;

pub(crate) use json::ToJson;
pub(crate) use mode::{
    InterruptedError, ModeSpec, NonTtyFormat, OUTPUT_OPTIONS_HEADING, OutputFormat, StableLabel,
    UsageError, arm_startup_notices, emit_startup_notices, init_early, init_requested,
    is_json_mode, pre_scan_early, resolve, resolve_with_stdin_tui, set_non_tty_preference,
};
pub(crate) use policy::{
    ConsoleMode, color_probe_allowed, console_mode, early_clap_color, progress_enabled,
    prompts_enabled, selector_enabled, stderr_color_enabled, stderr_console_mode,
    stdout_color_enabled,
};
pub(crate) use render::{ToConsole, render_console_json, render_table};
pub(crate) use tsv::{ToTsv, TsvArgs, TsvColumn, TsvColumnsArgs, TsvHeaderArgs};
