//! Shared managed-instance CLI option groups, Host shim helpers, and lifecycle execution flows.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;
use kacco::operations::shim::{LaunchOverrides, MemorySpec, ShortcutOverride};
use kacco_rich::rich;

use crate::help;

pub(crate) mod attach;
pub(crate) mod exec;
pub(crate) mod kill;
pub(crate) mod launch;
pub(crate) mod logs;
pub(crate) mod reload;
pub(crate) mod shim_support;
pub(crate) mod status;
pub(crate) mod stop;
pub(crate) mod wait;

/// Platform modifier key name (`Option` on macOS, `Alt` elsewhere) used by inline attach resize help.
pub(crate) use crate::display::server::attach::modifier_name;

/// The registered workspace directory that a managed command targets (`[PATH]`).
#[derive(Debug, Args)]
pub(crate) struct TargetArgs {
    /// Registered server or node directory on the selected host (or `@route[/subroute...]` for a running cluster child).
    #[arg(value_name = "PATH", default_value = ".")]
    pub(crate) server: PathBuf,
}

/// The registered workspace directory for managed commands whose positional arguments are occupied (`-s, --server <PATH>`).
#[derive(Debug, Args)]
pub(crate) struct ServerFlagArgs {
    /// Registered server or node directory on the selected host (or `@route[/subroute...]` for a running cluster child).
    #[arg(short = 's', long, value_name = "PATH", default_value = ".")]
    pub(crate) server: PathBuf,
}

/// Inline attachment presentation; ignored when `--detach` is used.
#[derive(Debug, Args)]
#[command(next_help_heading = "Mode options")]
pub(crate) struct AttachmentArgs {
    /// Disable the inline interface and use Console/Raw output.
    #[arg(long)]
    pub(crate) no_ui: bool,
    #[arg(
        long,
        value_parser = clap::value_parser!(u16).range(3..),
        help = help::inline(&rich!(
            "Initial inline input height (min `3`, default from `frontend/server.toml`: `4`); `{}+Up/Down` adjusts while attached",
            modifier_name()
        ))
    )]
    pub(crate) input_height: Option<u16>,
}

impl AttachmentArgs {
    /// Resolves `--input-height`, falling back to `frontend/server.toml`.
    pub(crate) fn resolved_input_height(&self) -> u16 {
        self.input_height
            .unwrap_or(crate::config::get().server.attach.input_height)
    }
}

/// Generic configuration overrides (`-O`) and the composite heap memory option (`-m`).
#[derive(Debug, Args)]
#[command(next_help_heading = "Override options")]
pub(crate) struct OverrideArgs {
    #[arg(
        short = 'O',
        long = "override",
        value_name = "KEY=VALUE",
        help = help::inline(&rich!(
            "Override a configuration field for this launch (lists: `=` or `+` appends; `:=` clears and sets)"
        ))
    )]
    pub(crate) overrides: Vec<String>,
    #[arg(
        short = 'm',
        long,
        value_name = "[INITIAL:]MAXIMUM",
        help = help::inline(&rich!(
            "Override maximum heap, optionally also initial heap (`INITIAL:MAXIMUM`)"
        ))
    )]
    pub(crate) memory: Option<String>,
}

impl OverrideArgs {
    /// Builds domain-neutral [`LaunchOverrides`] to be bound against the target workspace on the Host.
    pub(crate) fn into_launch_overrides(
        self,
        shortcuts: Vec<ShortcutOverride>,
    ) -> Result<LaunchOverrides> {
        let memory = self
            .memory
            .as_deref()
            .map(MemorySpec::parse)
            .transpose()?;
        Ok(LaunchOverrides {
            assignments: self.overrides,
            memory,
            shortcuts,
        })
    }
}
