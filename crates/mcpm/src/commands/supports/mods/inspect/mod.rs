//! Shared metadata and dependency presentation over Host inspection operations.

use anyhow::Result;
use kacco::operations::mods::{
    self,
    loading::inspection::{Event, File, Input, Validator},
};

use super::source_path::PathArgs;
use crate::output::{
    self as output_mode, ModeSpec, TsvArgs,
    shared::mods::{deps, info},
};

mod loading;
mod output;
pub(in crate::commands) use deps::DepsColumn;
pub(in crate::commands) use loading::LoadingArgs;
use output::Presentation;

#[derive(Clone, Copy)]
pub(in crate::commands) enum Display<'a> {
    Info,
    Dependencies {
        paths: &'a PathArgs,
        tsv: &'a TsvArgs<DepsColumn>,
    },
}

impl Display<'_> {
    fn command_name(self) -> &'static str {
        match self {
            Self::Info => "mods info",
            Self::Dependencies { .. } => "mods deps",
        }
    }

    fn mode(self) -> ModeSpec {
        match self {
            Self::Info => info::MODE,
            Self::Dependencies { .. } => deps::MODE,
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Info => "mod information",
            Self::Dependencies { .. } => "dependency declarations",
        }
    }
}

pub(in crate::commands) fn run(
    mut input: Input,
    display: Display<'_>,
    ssh: crate::ssh::SshArgs,
) -> Result<()> {
    let format = output_mode::resolve(display.command_name(), display.mode())?;
    crate::commands::execution::Runtime::new()?.block_on(async {
        let executor = super::target::executor(&mut input.scope, ssh).await?;
        let mut stream = match display {
            Display::Info => executor.call::<mods::info::Info>(input).await?,
            Display::Dependencies { .. } => executor.call::<mods::deps::Deps>(input).await?,
        };
        let mut presentation = Presentation::new(display, format, executor.is_remote());
        let mut validator = Validator::default();
        while let Some(event) = stream.next().await {
            let event = event?;
            validator.accept(&event)?;
            presentation.event(event)?;
        }
        validator.finish()?;
        presentation.finish()
    })
}
