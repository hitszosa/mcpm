//! Shared execution flow for `mcpm config` and `mcpm node config`.

use std::{
    io::{self, BufRead, Read, Write},
    path::Path,
};

use anyhow::{Context, Result, ensure};
use kacco::{
    operations::config::{
        ConfigMutation, ConfigPath, Get, GetInput, Mutate, MutateInput, PathInput, Schema,
        SchemaInput, Show, ShowInput, Validate, ValidateInput, ValueTypeHint,
    },
    workspace::HostDomain,
};

use crate::{
    commands::{CommandOutcome, execution::Runtime},
    output::{
        self, OutputFormat, UsageError, render_console_json, render_table,
        shared::config as config_output,
    },
    ssh::SshArgs,
};

mod args;

pub(crate) use args::{
    AutoConfigTarget, ConfigArgs, ConfigOp, ConfigTargetArg, NodeConfigTarget, configure_command,
};

/// Executes any `mcpm [node] config` subcommand with fail-fast format and CLI validation.
pub(crate) fn run<T: ConfigTargetArg>(
    args: ConfigArgs<T>,
    expected_domain: Option<HostDomain>,
    ssh: SshArgs,
) -> Result<CommandOutcome> {
    let target = args.resolved_target();
    let explicit_target = args.target.map(ConfigTargetArg::into_target);
    let root_tsv = args.tsv;
    let server = args.server;
    let op = args
        .command
        .unwrap_or_else(|| ConfigOp::Show(args::ShowArgs::default()));

    // Resolve output format BEFORE connecting to Host or starting the async runtime so
    // unsupported formats (`--tui`, `--tsv` on non-`show` or `--raw-file`) fail fast with exit 2.
    let format = resolve_op_format(&op)?;

    if !matches!(op, ConfigOp::Show(_)) && (root_tsv.headers() || root_tsv.is_explicit()) {
        return Err(UsageError::InvalidArgument(
            "`-H`/`--headers` and `--columns`/`--column` are only supported with `config show` (without `--raw-file`)"
                .to_owned(),
        )
        .into());
    }

    match op {
        ConfigOp::Show(show) => {
            let has_tsv_flags = root_tsv.headers()
                || root_tsv.is_explicit()
                || show.tsv.headers()
                || show.tsv.is_explicit();
            if show.raw_file && has_tsv_flags {
                return Err(UsageError::InvalidArgument(
                    "`-H`/`--headers` and `--columns`/`--column` are not supported with `config show --raw-file`"
                        .to_owned(),
                )
                .into());
            }
            let headers = root_tsv.headers() || show.tsv.headers();
            let columns = merge_show_columns(&root_tsv, &show.tsv);
            let runtime = Runtime::new()?;
            let (output, remote) = runtime.block_on(async {
                let resolved = ssh.connect_workspace(server).await?;
                let output = resolved
                    .executor
                    .call::<Show>(ShowInput {
                        server: resolved.path,
                        expected_domain,
                        target,
                        raw_file: show.raw_file,
                        show_secrets: show.show_secrets,
                    })
                    .await?;
                Ok::<_, anyhow::Error>((output, resolved.remote))
            })?;
            let view = config_output::Show {
                output: &output,
                raw_file: show.raw_file,
                remote: remote.as_ref(),
            };
            let mut stdout = io::stdout().lock();
            if show.raw_file {
                render_console_json(&mut stdout, &view, format)
                    .context("failed to write config show output")?;
            } else {
                render_table(&mut stdout, &view, format, &columns, headers)
                    .context("failed to write config show output")?;
            }
            stdout.flush().context("failed to flush config show output")?;
            Ok(CommandOutcome::Completed)
        }
        ConfigOp::Get(get) => {
            let keys = collect_keys(get.keys, get.stdin)?;
            let runtime = Runtime::new()?;
            let output = runtime.block_on(async {
                let resolved = ssh.connect_workspace(server).await?;
                resolved
                    .executor
                    .call::<Get>(GetInput {
                        server: resolved.path,
                        expected_domain,
                        target,
                        keys,
                        default: get.default,
                    })
                    .await
            })?;
            let view = config_output::Get { output: &output };
            let mut stdout = io::stdout().lock();
            render_console_json(&mut stdout, &view, format)
                .context("failed to write config get output")?;
            stdout.flush().context("failed to flush config get output")?;
            Ok(CommandOutcome::Completed)
        }
        ConfigOp::Set(set) => {
            let value_type = set.value_type.into_hint();
            if !target.supports_explicit_value_type() && value_type != ValueTypeHint::Auto {
                return Err(UsageError::InvalidArgument(
                    "explicit --type is not supported for server.properties; all values are strings"
                        .to_owned(),
                )
                .into());
            }
            let mutations = set
                .exprs
                .into_iter()
                .map(|expr| ConfigMutation::Set { expr, value_type })
                .collect();
            run_mutate(
                MutateInput {
                    server,
                    expected_domain,
                    target,
                    mutations,
                    create: set.create,
                    force: set.force,
                    dry_run: set.dry_run,
                    show_secrets: set.show_secrets,
                },
                format,
                ssh,
            )
        }
        ConfigOp::Unset(unset) => {
            let keys = collect_keys(unset.keys, unset.stdin)?;
            let mutations = keys
                .into_iter()
                .map(|key| ConfigMutation::Unset { key })
                .collect();
            run_mutate(
                MutateInput {
                    server,
                    expected_domain,
                    target,
                    mutations,
                    create: false,
                    force: unset.force,
                    dry_run: unset.dry_run,
                    show_secrets: false,
                },
                format,
                ssh,
            )
        }
        ConfigOp::Patch(patch) => {
            let value = read_patch_json(patch.patch, patch.file.as_deref(), patch.stdin)?;
            run_mutate(
                MutateInput {
                    server,
                    expected_domain,
                    target,
                    mutations: vec![ConfigMutation::Patch { patch: value }],
                    create: patch.create,
                    force: patch.force,
                    dry_run: patch.dry_run,
                    show_secrets: patch.show_secrets,
                },
                format,
                ssh,
            )
        }
        ConfigOp::Validate(validate) => {
            let runtime = Runtime::new()?;
            let output = runtime.block_on(async {
                let resolved = ssh.connect_workspace(server).await?;
                resolved
                    .executor
                    .call::<Validate>(ValidateInput {
                        server: resolved.path,
                        expected_domain,
                        target: explicit_target,
                        all: validate.all,
                    })
                    .await
            })?;
            let view = config_output::Validate { output: &output };
            let mut stdout = io::stdout().lock();
            render_console_json(&mut stdout, &view, format)
                .context("failed to write config validate output")?;
            stdout
                .flush()
                .context("failed to flush config validate output")?;
            if output.valid {
                Ok(CommandOutcome::Completed)
            } else {
                Ok(CommandOutcome::Exited(1))
            }
        }
        ConfigOp::Schema(schema) => {
            let runtime = Runtime::new()?;
            let output = runtime.block_on(async {
                let resolved = ssh.connect_workspace(server).await?;
                resolved
                    .executor
                    .call::<Schema>(SchemaInput {
                        server: resolved.path,
                        expected_domain,
                        target,
                        prefix: schema.prefix,
                    })
                    .await
            })?;
            let view = config_output::Schema { output: &output };
            let mut stdout = io::stdout().lock();
            render_console_json(&mut stdout, &view, format)
                .context("failed to write config schema output")?;
            stdout
                .flush()
                .context("failed to flush config schema output")?;
            Ok(CommandOutcome::Completed)
        }
        ConfigOp::Path => {
            let runtime = Runtime::new()?;
            let output = runtime.block_on(async {
                let resolved = ssh.connect_workspace(server).await?;
                resolved
                    .executor
                    .call::<ConfigPath>(PathInput {
                        server: resolved.path,
                        expected_domain,
                        target,
                    })
                    .await
            })?;
            let view = config_output::Path { output: &output };
            let mut stdout = io::stdout().lock();
            render_console_json(&mut stdout, &view, format)
                .context("failed to write config path output")?;
            stdout.flush().context("failed to flush config path output")?;
            if format == OutputFormat::Console {
                let mut stderr = io::stderr().lock();
                config_output::write_path_notices(&mut stderr, &output)
                    .context("failed to write config path notices")?;
                stderr
                    .flush()
                    .context("failed to flush config path notices")?;
            }
            Ok(CommandOutcome::Completed)
        }
    }
}

fn merge_show_columns(
    root: &crate::output::TsvArgs<config_output::ShowColumn>,
    sub: &crate::output::TsvArgs<config_output::ShowColumn>,
) -> Vec<config_output::ShowColumn> {
    use crate::output::TsvColumn;
    if !root.is_explicit() && !sub.is_explicit() {
        return config_output::ShowColumn::DEFAULTS.to_vec();
    }
    config_output::ShowColumn::ALL
        .iter()
        .copied()
        .filter(|col| {
            root.columns.columns.contains(col)
                || root.columns.column.contains(col)
                || sub.columns.columns.contains(col)
                || sub.columns.column.contains(col)
        })
        .collect()
}

fn resolve_op_format(op: &ConfigOp) -> Result<OutputFormat> {
    let resolved = match op {
        ConfigOp::Show(show) if show.raw_file => {
            output::resolve("config show --raw-file", config_output::CONSOLE_JSON_MODE)?
        }
        ConfigOp::Show(_) => output::resolve("config show", config_output::SHOW_MODE)?,
        ConfigOp::Get(_) => output::resolve("config get", config_output::CONSOLE_JSON_MODE)?,
        ConfigOp::Set(_) => output::resolve("config set", config_output::CONSOLE_JSON_MODE)?,
        ConfigOp::Unset(_) => output::resolve("config unset", config_output::CONSOLE_JSON_MODE)?,
        ConfigOp::Patch(_) => output::resolve("config patch", config_output::CONSOLE_JSON_MODE)?,
        ConfigOp::Validate(_) => {
            output::resolve("config validate", config_output::CONSOLE_JSON_MODE)?
        }
        ConfigOp::Schema(_) => output::resolve("config schema", config_output::CONSOLE_JSON_MODE)?,
        ConfigOp::Path => output::resolve("config path", config_output::CONSOLE_JSON_MODE)?,
    };
    Ok(resolved)
}

fn run_mutate(mut input: MutateInput, format: OutputFormat, ssh: SshArgs) -> Result<CommandOutcome> {
    let runtime = Runtime::new()?;
    let output = runtime.block_on(async {
        let resolved = ssh.connect_workspace(input.server).await?;
        input.server = resolved.path;
        resolved.executor.call::<Mutate>(input).await
    })?;

    let view = config_output::Mutate { output: &output };
    let mut stdout = io::stdout().lock();
    render_console_json(&mut stdout, &view, format)
        .context("failed to write config mutation output")?;
    stdout
        .flush()
        .context("failed to flush config mutation output")?;

    if format == OutputFormat::Console {
        let mut stderr = io::stderr().lock();
        config_output::write_mutate_notices(&mut stderr, &output)
            .context("failed to write config mutation notices")?;
        stderr
            .flush()
            .context("failed to flush config mutation notices")?;
    }

    Ok(CommandOutcome::Completed)
}

fn collect_keys(mut keys: Vec<String>, read_stdin: bool) -> Result<Vec<String>> {
    if read_stdin {
        let stdin = io::stdin();
        for (line_no, line) in stdin.lock().lines().enumerate() {
            let line = line.with_context(|| format!("failed to read stdin line {}", line_no + 1))?;
            let trimmed = line.strip_suffix('\r').unwrap_or(&line).trim();
            if trimmed.is_empty() {
                continue;
            }
            keys.push(trimmed.to_owned());
        }
    }
    ensure!(
        !keys.is_empty(),
        "at least one configuration key is required"
    );
    Ok(keys)
}

fn read_patch_json(
    inline: Option<String>,
    file: Option<&Path>,
    read_stdin: bool,
) -> Result<serde_json::Value> {
    let raw = if let Some(text) = inline {
        text
    } else if let Some(path) = file {
        std::fs::read_to_string(path)
            .with_context(|| format!("failed to read patch file {path:?}"))?
    } else if read_stdin {
        let mut buf = String::new();
        io::stdin()
            .lock()
            .read_to_string(&mut buf)
            .context("failed to read JSON merge patch from stdin")?;
        buf
    } else {
        anyhow::bail!("provide an inline JSON patch, --file <PATH>, or -i/--stdin");
    };

    let value: serde_json::Value =
        serde_json::from_str(&raw).context("failed to parse RFC 7396 JSON Merge Patch")?;
    ensure!(
        value.is_object(),
        "RFC 7396 JSON Merge Patch document must be a JSON object"
    );
    Ok(value)
}
