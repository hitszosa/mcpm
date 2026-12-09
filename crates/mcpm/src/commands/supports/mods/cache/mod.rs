//! Executor orchestration and presentation for Host-owned explicit Mod caching.

pub(in crate::commands) use kacco::operations::mods::cache::{Event, Record, Stage, Status};
pub(in crate::commands) mod args;
pub(in crate::commands) mod identification;
pub(in crate::commands) mod output;
mod validation;

pub(in crate::commands) async fn run(
    executor: &kacco_exec::service::Executor,
    scope: kacco::operations::mods::loading::ScopeInput,
    selection: kacco::operations::mods::loading::selection::SelectionInput,
    writing: args::WriteArgs,
    specifications: &[kacco::operations::mods::source::Configuration],
    mirror_overrides: kacco::config::MirrorOverrides,
    mut output: output::Presentation,
) -> anyhow::Result<crate::commands::CommandOutcome> {
    identification::run(
        executor,
        scope,
        selection,
        writing,
        specifications,
        mirror_overrides,
        &mut output,
    )
    .await?;
    output.finish()
}
