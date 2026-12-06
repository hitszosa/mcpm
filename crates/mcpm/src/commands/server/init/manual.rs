//! Maps explicit server init options to typed launch configuration and persistent conf overrides.

use anyhow::Result;
use clap::Args;
use kacco_lib::local::mc::server::config::{
    Arguments, ConfigurationDraft, ConfigurationOverrides, JavaEntry, LaunchConfig, Platform,
};
use kacco_rich::rich;

use crate::{commands::supports::manual_entry, help};

#[derive(Debug, Args)]
pub(super) struct ManualArgs {
    #[arg(
        short = 'e',
        long,
        value_parser = manual_entry::parse_entry,
        requires_all = ["minecraft_version", "loader"],
        conflicts_with_all = ["remote", "start_script", "ignore_unknown_vars"],
        help_heading = "Manual launch options",
        help = manual_entry::entry_help()
    )]
    entry: Option<JavaEntry>,
    #[arg(
        long,
        value_name = "PLATFORM",
        value_parser = manual_entry::parse_launch_platform,
        requires = "entry",
        help_heading = "Manual launch options",
        help = manual_entry::launch_platform_help()
    )]
    launch_platform: Option<Platform>,
    #[command(flatten)]
    process: manual_entry::ManualProcessArgs,
    #[arg(
        short = 'c',
        long,
        value_name = "KEY=VALUE",
        requires_all = ["minecraft_version", "loader"],
        conflicts_with_all = ["remote", "start_script", "ignore_unknown_vars"],
        help_heading = "Manual launch options",
        help = help::inline(&rich!(
            "Set a `conf.toml` field by full path or shortcut name (lists: `=`/`+`/`+=` appends, `:=` replaces)"
        ))
    )]
    conf: Vec<String>,
}

impl ManualArgs {
    pub(super) fn build(self) -> Result<(Option<ConfigurationDraft>, ConfigurationOverrides)> {
        let mut overrides = ConfigurationOverrides::default();
        for setting in self.conf {
            overrides.parse_with_aliases(&setting)?;
        }
        let Some(entry) = self.entry else {
            return Ok((None, overrides));
        };
        let spec = self.process.build(entry, self.launch_platform)?;
        let launch = LaunchConfig {
            version: 1,
            platform: spec.platform,
            process: spec.process,
            jvm: Arguments {
                extra_arguments: spec.jvm_args,
            },
            entry: spec.entry,
            application: Arguments {
                extra_arguments: spec.app_args,
            },
        };
        Ok((
            Some(ConfigurationDraft {
                launch,
                imported: Vec::new(),
            }),
            overrides,
        ))
    }
}
