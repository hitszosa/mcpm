//! Child process streams, environment overrides, and resource verification options.

// Imports

use std::ffi::OsString;

use clap::{Args, ValueEnum};
use kacco_lib::local::mc::client::launch::{LaunchOptions, ProcessStream};
use kacco_rich::rich;

use crate::{
    help,
    output::{OutputFormat, UsageError},
};

#[derive(Clone, Copy, ValueEnum, Debug)]
enum GameOutput {
    Inherit,
    Null,
}

#[derive(Clone, Copy, ValueEnum, Debug)]
enum Verify {
    None,
    Default,
    Strict,
    Shallow,
}

#[derive(Args)]
#[command(next_help_heading = "Process")]
pub(super) struct ProcessArgs {
    #[arg(
        long,
        value_enum,
        help = help::inline(&rich!(
            "Child stdout/stderr handling: defaults to `inherit` in Console mode and `null` in JSON mode; `inherit` cannot be combined with `--json`"
        ))
    )]
    game_output: Option<GameOutput>,
    #[arg(
        long,
        help = help::inline(&rich!(
            "Clear inherited child environment before applying `--env` entries"
        ))
    )]
    clear_env: bool,
    /// Set a child environment variable; repeatable.
    #[arg(long, value_name = "KEY=VALUE", value_parser = assignment)]
    env: Vec<(OsString, OsString)>,
    #[arg(
        long,
        value_name = "KEY",
        help = help::inline(&rich!(
            "Remove a child environment variable; takes precedence over `--env`"
        ))
    )]
    unset_env: Vec<OsString>,
    #[arg(
        long,
        value_enum,
        help = help::inline(&rich!(
            "Pre-launch resource check (default: [none](primary) from `client.toml`): `default` uses check policies, `strict` hashes all, `shallow` checks sizes"
        ))
    )]
    verify: Option<Verify>,
}

impl std::fmt::Debug for ProcessArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProcessArgs")
            .field("game_output", &self.game_output)
            .field("clear_env", &self.clear_env)
            .field(
                "env_keys",
                &self.env.iter().map(|(key, _)| key).collect::<Vec<_>>(),
            )
            .field("unset_env", &self.unset_env)
            .field("verify", &self.verify)
            .finish()
    }
}

fn assignment(value: &str) -> Result<(OsString, OsString), String> {
    let (key, value) = value.split_once('=').ok_or("expected KEY=VALUE")?;
    if key.is_empty() || key.contains('\0') {
        return Err("expected a nonempty environment key without NUL".into());
    }
    Ok((key.into(), value.into()))
}

impl ProcessArgs {
    pub(super) fn resolve_game_output(
        &self,
        format: OutputFormat,
    ) -> Result<ProcessStream, UsageError> {
        match (format, self.game_output) {
            (OutputFormat::Json, Some(GameOutput::Inherit)) => Err(UsageError::InvalidArgument(
                "`--game-output inherit` cannot be combined with JSON output; omit `--game-output` or pass `--game-output null`".to_owned(),
            )),
            (OutputFormat::Json, None | Some(GameOutput::Null)) => Ok(ProcessStream::Null),
            (_, Some(GameOutput::Null)) => Ok(ProcessStream::Null),
            (_, None | Some(GameOutput::Inherit)) => Ok(ProcessStream::Inherit),
        }
    }

    pub(super) fn apply(&self, options: &mut LaunchOptions, game_output: ProcessStream) {
        options.process.clear_environment = self.clear_env;
        options.process.stdin = ProcessStream::Null;
        options.process.stdout = game_output;
        options.process.stderr = game_output;
        for (key, value) in &self.env {
            options
                .process
                .environment
                .insert(key.clone().into(), Some(value.clone()));
        }
        for key in &self.unset_env {
            options.process.environment.insert(key.clone().into(), None);
        }
        let client_config = &crate::config::get().client;
        let policy = match self.verify {
            Some(Verify::None) => kacco_lib::local::mc::client::ClientVerifyPolicy::None,
            Some(Verify::Default) => kacco_lib::local::mc::client::ClientVerifyPolicy::Default,
            Some(Verify::Strict) => kacco_lib::local::mc::client::ClientVerifyPolicy::Hash,
            Some(Verify::Shallow) => kacco_lib::local::mc::client::ClientVerifyPolicy::Size,
            None => client_config.launch.verify,
        };
        options.verification = policy.into_check_options(client_config.check);
    }
}
