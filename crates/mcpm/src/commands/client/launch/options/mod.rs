//! Compose CLI launch options into the library launch configuration.

// Imports

use clap::Args;
use kacco_lib::local::mc::client::{
    MinecraftVersion, RuleEnvironment,
    launch::{LaunchOptions, ProcessStream},
};

use crate::output::{OutputFormat, UsageError};

// Private Modules

mod game;
mod identity;
mod process;
mod runtime;

#[derive(Args, Debug)]
pub(super) struct OptionArgs {
    #[command(flatten)]
    runtime: runtime::RuntimeArgs,
    #[command(flatten)]
    identity: identity::IdentityArgs,
    #[command(flatten)]
    game: game::GameArgs,
    #[command(flatten)]
    process: process::ProcessArgs,
}

impl OptionArgs {
    pub(super) fn resolve_game_output(
        &self,
        format: OutputFormat,
    ) -> Result<ProcessStream, UsageError> {
        self.process.resolve_game_output(format)
    }

    pub(super) fn build(
        &self,
        version: &MinecraftVersion,
        rules: &RuleEnvironment,
        game_output: ProcessStream,
    ) -> anyhow::Result<LaunchOptions> {
        let client_config = &crate::config::get().client;
        let java = self
            .runtime
            .java
            .clone()
            .unwrap_or_else(|| client_config.java.executable.clone().into());
        let mut options = LaunchOptions::new(java, self.identity.build(), rules.clone());
        options.launcher = client_config.launch.launcher_info();
        self.runtime.apply(&mut options);
        self.game.apply(&mut options, version)?;
        self.process.apply(&mut options, game_output);
        Ok(options)
    }
}
