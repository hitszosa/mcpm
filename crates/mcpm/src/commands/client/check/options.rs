//! CLI verification modes and resource-specific check options.

use clap::{Args, ValueEnum};
use mcpm_lib::local::mc::client::{CheckOptionValue, CheckOptions};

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
pub(super) struct OptionArgs {
    /// Verify every category using size and SHA-1; conflicts with individual policies.
    #[arg(long, conflicts_with_all = ["shallow", "libraries", "assets", "asset_index", "version_jar", "logging"])]
    strict: bool,
    /// Verify every category using size only; conflicts with individual policies.
    #[arg(long, conflicts_with_all = ["libraries", "assets", "asset_index", "version_jar", "logging"])]
    shallow: bool,
    /// Library/native verification: size, size then SHA-1, or skip.
    #[arg(long, value_enum)]
    libraries: Option<Mode>,
    /// Asset object verification: size, size then SHA-1, or skip.
    #[arg(long, value_enum)]
    assets: Option<Mode>,
    /// Asset index verification; skipped indexes are still read when assets need them.
    #[arg(long, value_enum)]
    asset_index: Option<Mode>,
    /// Client JAR verification, respecting jar aliases and inherited base versions.
    #[arg(long, value_enum)]
    version_jar: Option<Mode>,
    /// Verify the declared client logging configuration: size, hash, or skip.
    #[arg(long, value_enum)]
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
