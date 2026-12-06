//! Manual local Velocity node registration (`node.init`) and remote Host validation
//! (`node.init.prepare_remote`).

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use kacco_exec::{
    error::CombinedError,
    operation::{Operation, StreamingOutput},
};
use kacco_lib::local::node::{
    NodeMetadata, NodeWorkspaceError,
    config::{
        self as node_config, JavaEntry, NodeConfigAction, NodeOverrides, NodePublication,
        NodeTemplateInput, Process, PublishedNode, WorkspaceLock,
    },
};
use serde::{Deserialize, Serialize};

use super::info::NodeInfo;
use crate::{
    operations::git,
    workspace::{self, Kind, Writer},
};

/// Manual local Velocity node registration (`node.init`).
pub struct Init;

impl Operation for Init {
    const ID: &'static str = "node.init";
    type Input = Initialize;
    type Output = StreamingOutput<InitEvent>;

    async fn run(input: Initialize) -> Result<Self::Output> {
        let backend_config = crate::config::current();
        Ok(StreamingOutput::new(move |sender| async move {
            let progress = sender.clone();
            let runtime = tokio::runtime::Handle::current();
            let result = tokio::task::spawn_blocking(move || {
                initialize(
                    input,
                    &backend_config,
                    || Ok(()),
                    |phase| {
                        runtime.block_on(progress.send(InitEvent::Stage(phase)))?;
                        Ok(())
                    },
                )
            })
            .await??;
            sender.send(InitEvent::Initialized(Box::new(result))).await?;
            Ok(())
        }))
    }
}

/// Host-only validation and optional Git preparation before a local Remote stub is registered
/// targeting a Velocity Node (`node.init.prepare_remote`).
pub struct PrepareRemote;

impl Operation for PrepareRemote {
    const ID: &'static str = "node.init.prepare_remote";
    type Input = PrepareRemoteInput;
    type Output = Initialized;

    async fn run(input: PrepareRemoteInput) -> Result<Initialized> {
        let backend_config = crate::config::current();
        tokio::task::spawn_blocking(move || {
            git::validate_options(input.git, input.no_git)?;
            let canonical = fs::canonicalize(&input.path).with_context(|| {
                format!("failed to resolve remote node directory {:?}", input.path)
            })?;
            let node = workspace::inspect_node(canonical)?;
            let git = if input.no_git {
                None
            } else {
                Some(git::ensure_repository(node.path(), input.git)?)
            };
            let info = NodeInfo::from_node(&node, input.full_command, &backend_config)?;
            Ok(Initialized {
                node: info,
                git,
                publication: None,
            })
        })
        .await?
    }
}

/// Request payload for `node.init`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Initialize {
    #[serde(default = "default_path")]
    pub path: PathBuf,
    pub metadata: NodeMetadata,
    #[serde(default)]
    pub force: bool,
    #[serde(default)]
    pub no_git: bool,
    #[serde(default)]
    pub git: bool,
    #[serde(default)]
    pub full_command: bool,
    /// `None` registers `.mcpm/node.json` only and keeps any existing `node.toml` untouched.
    /// `Some` generates and publishes `node.toml` subject to its overwrite flags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<NodeConfigInit>,
}

/// Manual `node.toml` generation inputs supplied alongside `-e`/`--entry`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeConfigInit {
    pub entry: JavaEntry,
    #[serde(default)]
    pub process: Process,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jvm_args: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proxy_args: Vec<String>,
    #[serde(default, skip_serializing_if = "NodeOverrides::is_empty")]
    pub overrides: NodeOverrides,
    /// Allow replacing an existing `node.toml` (`--foverride-node` / `-F`).
    #[serde(default)]
    pub replace_node_toml: bool,
    /// Keep an existing `node.toml` untouched (`--preserve-node`).
    #[serde(default)]
    pub preserve_node_toml: bool,
}

/// Request payload for `node.init.prepare_remote`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrepareRemoteInput {
    pub path: PathBuf,
    #[serde(default)]
    pub no_git: bool,
    #[serde(default)]
    pub git: bool,
    #[serde(default)]
    pub full_command: bool,
}

/// Streaming events emitted by `node.init`.
#[derive(Debug, Serialize, Deserialize)]
pub enum InitEvent {
    Stage(Phase),
    Initialized(Box<Initialized>),
}

/// Execution phases reported by `node.init`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Validating,
    Writing,
}

/// Final outcome returned by `node.init` and `node.init.prepare_remote`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Initialized {
    pub node: NodeInfo,
    pub git: Option<git::Outcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publication: Option<Publication>,
}

/// Filesystem publication diagnostics for `node.init`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    pub created: Vec<PathBuf>,
    pub replaced: Vec<PathBuf>,
    pub preserved: Vec<PathBuf>,
    pub removed: Vec<PathBuf>,
    pub entry_configured: bool,
}

impl From<PublishedNode> for Publication {
    fn from(value: PublishedNode) -> Self {
        Self {
            created: value.created,
            replaced: value.replaced,
            preserved: value.preserved,
            removed: value.removed,
            entry_configured: value.entry_configured,
        }
    }
}

fn initialize(
    args: Initialize,
    backend_config: &crate::config::BackendConfig,
    checkpoint: impl Fn() -> Result<()>,
    phase: impl Fn(Phase) -> Result<()>,
) -> Result<Initialized> {
    checkpoint()?;
    phase(Phase::Validating)?;
    git::validate_options(args.git, args.no_git)?;
    args.metadata
        .validate()
        .map_err(NodeWorkspaceError::into_diagnostic)?;
    workspace::require_init_kind(&args.path, Kind::Node)?;
    require_replaceable_registration(&args.path, args.force)?;
    if !args.force {
        WorkspaceLock::require_clean(&args.path)?;
    }
    let _ = prepare_node_toml(&args.path, args.config.as_ref())?;

    checkpoint()?;
    phase(Phase::Writing)?;
    checkpoint()?;

    let writer = Writer::acquire_unprepared(&args.path)?;
    let validated = (|| -> Result<Option<(String, bool)>> {
        args.metadata
            .validate()
            .map_err(NodeWorkspaceError::into_diagnostic)?;
        workspace::require_init_kind(&args.path, Kind::Node)?;
        require_replaceable_registration(&args.path, args.force)?;
        if !args.force {
            WorkspaceLock::require_clean(&args.path)?;
        }
        prepare_node_toml(&args.path, args.config.as_ref())
    })();
    let rendered = match validated {
        Ok(rendered) => rendered,
        Err(error) => {
            return match writer.discard_unpublished_directory() {
                Ok(()) => Err(error),
                Err(cleanup) => Err(CombinedError::new(error, cleanup).into()),
            };
        }
    };

    writer.ensure_gitignore()?;
    let git_outcome = if args.no_git {
        None
    } else {
        Some(git::ensure_repository(&args.path, args.git)?)
    };

    let (config_action, replace_node_toml) = match &rendered {
        Some((text, replace)) => (NodeConfigAction::Write(text.as_str()), *replace),
        None => (NodeConfigAction::Keep, false),
    };
    let replace_existing = args.force || replace_node_toml;
    let published = node_config::commit(
        &args.path,
        writer.lock(),
        NodePublication {
            identity: &args.metadata,
            config: config_action,
            replace_existing,
            recover_pending: args.force,
        },
    )?;
    writer.mark_node().context(
        "Local node registration/configuration was written, but publishing workspace manifest failed; inspect the completed files before retrying",
    )?;
    drop(writer);

    let node = NodeInfo::from_node(&published.node, args.full_command, backend_config)?;
    Ok(Initialized {
        node,
        git: git_outcome,
        publication: Some(published.into()),
    })
}

fn require_replaceable_registration(root: &Path, force: bool) -> Result<()> {
    let manifest = kacco_lib::config::layout::current().meta_path(root, "node.json");
    match fs::symlink_metadata(&manifest) {
        Ok(metadata) => {
            ensure!(
                force,
                "node registration already exists at {manifest:?}; use --force to replace it"
            );
            ensure!(
                !metadata.is_dir(),
                "node registration path is a directory: {manifest:?}"
            );
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("failed to inspect existing node registration"),
    }
    Ok(())
}

/// Validates and renders `node.toml` when requested, enforcing `--foverride-node` / `--preserve-node`.
/// Returns `Ok(Some((rendered_toml, replacing_existing)))` when `node.toml` should be written,
/// or `Ok(None)` when `node.toml` should be kept untouched.
fn prepare_node_toml(
    root: &Path,
    config: Option<&NodeConfigInit>,
) -> Result<Option<(String, bool)>> {
    let Some(cfg) = config else {
        return Ok(None);
    };
    ensure!(
        !(cfg.replace_node_toml && cfg.preserve_node_toml),
        "--foverride-node and --preserve-node cannot be used together"
    );
    let (rendered, _) = node_config::render_template(&NodeTemplateInput {
        entry: &cfg.entry,
        process: &cfg.process,
        overrides: &cfg.overrides,
        initial_jvm_args: &cfg.jvm_args,
        initial_proxy_args: &cfg.proxy_args,
    })?;

    let node_toml = root.join("node.toml");
    let exists = match fs::symlink_metadata(&node_toml) {
        Ok(metadata) => {
            ensure!(
                !metadata.is_dir(),
                "node configuration path is a directory: {node_toml:?}"
            );
            true
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error).context("failed to inspect existing node.toml"),
    };
    if !exists {
        return Ok(Some((rendered, false)));
    }
    if cfg.replace_node_toml {
        return Ok(Some((rendered, true)));
    }
    if cfg.preserve_node_toml {
        return Ok(None);
    }
    bail!(
        "node.toml already exists at {node_toml:?}; use --foverride-node (or -F) to replace it, or --preserve-node to keep the existing file"
    );
}

fn default_path() -> PathBuf {
    PathBuf::from(".")
}
