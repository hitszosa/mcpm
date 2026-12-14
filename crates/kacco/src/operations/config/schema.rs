//! Schema introspection Host operation (`config.schema`).

use anyhow::{Context, Result};
use kacco_exec::operation::Operation;

use super::{SchemaInput, SchemaOutput, resolve_workspace_target};

/// Returns the derived field schema for a workspace configuration file (`config.schema`).
pub struct Schema;

impl Operation for Schema {
    const ID: &'static str = "config.schema";
    type Input = SchemaInput;
    type Output = SchemaOutput;

    async fn run(input: Self::Input) -> Result<Self::Output> {
        tokio::task::spawn_blocking(move || {
            let (root, resolved) =
                resolve_workspace_target(&input.server, input.expected_domain, input.target)?;
            let file = resolved.resolve_path(&root)?;
            let schema = resolved.schema();
            let fields = schema.filter_fields(input.prefix.as_deref())?;

            Ok(SchemaOutput {
                domain: resolved.domain(),
                target: resolved.target(),
                file,
                filename: resolved.filename().to_owned(),
                strict: schema.strict,
                fields,
            })
        })
        .await
        .context("config.schema task panicked")?
    }
}
