//! CLI verification modes and resource-specific check options.

use clap::{Args, ValueEnum};
use kacco_lib::local::mc::client::{CheckOptionValue, CheckOptions};
use kacco_rich::rich;

use crate::help;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Mode {
    Size,
    Hash,
    Skip,
}

impl From<Mode> for CheckOptionValue {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::Size => Self::Size,
            Mode::Hash => Self::Hash,
            Mode::Skip => Self::Skip,
        }
    }
}

#[derive(Args, Debug)]
#[command(next_help_heading = "Verification options")]
pub(super) struct OptionArgs {
    #[arg(
        long,
        conflicts_with_all = ["shallow", "libraries", "assets", "asset_index", "version_jar", "logging"],
        help = help::inline(&rich!(
            "Verify every category using size and SHA-1; conflicts with individual policies"
        ))
    )]
    strict: bool,
    #[arg(
        long,
        conflicts_with_all = ["libraries", "assets", "asset_index", "version_jar", "logging"],
        help = help::inline(&rich!(
            "Verify every category using size only; conflicts with individual policies"
        ))
    )]
    shallow: bool,
    #[arg(
        long,
        value_enum,
        help = help::inline(&rich!(
            "Library/native policy: `size`, `hash` (size then SHA-1), or `skip` (default: [hash](primary))"
        ))
    )]
    libraries: Option<Mode>,
    #[arg(
        long,
        value_enum,
        help = help::inline(&rich!(
            "Asset object policy: `size`, `hash` (size then SHA-1), or `skip` (default: [size](primary))"
        ))
    )]
    assets: Option<Mode>,
    #[arg(
        long,
        value_enum,
        help = help::inline(&rich!(
            "Asset index policy (default: [hash](primary)); skipped indexes are still read when assets need them"
        ))
    )]
    asset_index: Option<Mode>,
    #[arg(
        long,
        value_enum,
        help = help::inline(&rich!(
            "Client JAR policy (default: [hash](primary)), respecting `jar` aliases and inherited base versions"
        ))
    )]
    version_jar: Option<Mode>,
    #[arg(
        long,
        value_enum,
        help = help::inline(&rich!(
            "Declared client logging config policy (default: [hash](primary))"
        ))
    )]
    logging: Option<Mode>,
}

impl OptionArgs {
    pub(super) fn selected(&self) -> CheckOptions {
        let preset = if self.strict {
            Some(CheckOptionValue::Hash)
        } else if self.shallow {
            Some(CheckOptionValue::Size)
        } else {
            None
        };
        if let Some(mode) = preset {
            return CheckOptions {
                libraries: mode,
                assets: mode,
                asset_index: mode,
                version_jar: mode,
                logging: mode,
            };
        }
        let defaults = crate::config::get().client.check;
        CheckOptions {
            libraries: self.libraries.map(Into::into).unwrap_or(defaults.libraries),
            assets: self.assets.map(Into::into).unwrap_or(defaults.assets),
            asset_index: self
                .asset_index
                .map(Into::into)
                .unwrap_or(defaults.asset_index),
            version_jar: self
                .version_jar
                .map(Into::into)
                .unwrap_or(defaults.version_jar),
            logging: self.logging.map(Into::into).unwrap_or(defaults.logging),
        }
    }
}
