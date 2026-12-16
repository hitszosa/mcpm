//! Sole TOML codec, validation, template rendering, 2-file atomic publication, and launch
//! preparation for local Velocity `node.toml` workspaces.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};

use crate::local::{
    java::command,
    managed::{
        jvm::{nonempty, validate_arguments},
        restart::{ExitMatcher, RestartMode},
    },
    node::{NODE_METADATA_VERSION, NodeMetadata, NodeWorkspaceError, metadata},
};

mod cluster;
pub use cluster::{
    ClusterConfig, ClusterPortPolicy, ClusterServerEntry, DEFAULT_CLUSTER_HOST,
    ExternalClusterServer, ManagedClusterServer, OnStopPolicy,
};
pub(crate) use cluster::validate_route_key;
mod types;
pub use types::*;
pub use crate::local::managed::overrides::ConfigurationShortcut;
/// Launch-only or initialization overrides validated against [`NodeConfig`].
pub type NodeOverrides = crate::local::managed::overrides::ConfigurationOverrides<NodeConfig>;
mod template;
pub use template::{NodeTemplateInput, default_template, render_template};
mod publication;
pub use publication::{
    NodeConfigAction, NodePublication, PendingPublication, PublicationRecoveryError, PublishedNode,
    WorkspaceLock, commit, recover_if_pending,
};
pub mod edit;
pub mod schema;
mod launch;
pub use launch::{
    CommandDescription, PreparedNodeLaunch, describe, describe_with_java, preflight_auth,
    prepare_launch_with_defaults, prepare_launch_with_progress,
};

pub use crate::local::managed::process::{
    ArgumentPort, ConfigurationRevision, ConfiguredPort, JavaConfig, LaunchPlan, PortSet,
    PrepareEvent, Stage, velocity_argument_port,
};

macro_rules! define_exit_matcher_subset {
    ($matchers:ident, $names:ident, [$($variant:ident),+ $(,)?]) => {
        /// Exit matchers supported by Velocity nodes (excludes Minecraft-specific `watchdog` and
        /// `other_crash`). Single truth shared between [`NodeConfig::validate_with_defaults`] and
        /// [`schema::node_schema`].
        pub const $matchers: &[ExitMatcher] = &[$(ExitMatcher::$variant),+];

        /// Canonical string names derived directly from [`NODE_ALLOWED_EXIT_MATCHERS`].
        pub const $names: &[&str] = &[$(ExitMatcher::$variant.as_str()),+];
    };
}

define_exit_matcher_subset!(
    NODE_ALLOWED_EXIT_MATCHERS,
    NODE_ALLOWED_EXIT_MATCHER_NAMES,
    [Crash, Exit, KilledByUser, KilledByKacco, Any]
);

/// Canonical `<root>/node.toml` path for a Velocity node workspace.
pub fn node_path(root: &Path) -> PathBuf {
    root.join("node.toml")
}

/// Local Velocity node configuration file presence for informational views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConfigurationFiles {
    pub node_toml: bool,
}

/// Inspects whether `<root>/node.toml` exists without parsing its contents.
pub fn configuration_files(root: &Path) -> Result<ConfigurationFiles> {
    Ok(ConfigurationFiles {
        node_toml: node_path(root)
            .try_exists()
            .context("failed to inspect node.toml")?,
    })
}

/// Single-read validated node configuration snapshot with exact BLAKE3 content hashes.
pub struct NodeConfigSnapshot {
    pub metadata: NodeMetadata,
    pub config: NodeConfig,
    pub revision: ConfigurationRevision,
}

/// Reads `<meta_dir>/node.json` and `node.toml` once each while the caller holds [`WorkspaceLock`],
/// validating metadata, `node.toml`, and `overrides` while computing exact BLAKE3 hashes.
pub fn read_snapshot_locked(
    root: &Path,
    lock: &WorkspaceLock,
    overrides: &NodeOverrides,
) -> Result<NodeConfigSnapshot> {
    lock.ensure_held_for(root, "reading node configuration snapshot")?;
    WorkspaceLock::require_clean(root)?;
    let manifest = crate::config::layout::current().meta_path(root, "node.json");
    let metadata_bytes = fs::read(&manifest).map_err(|source| {
        NodeWorkspaceError::ReadMetadata {
            path: manifest.clone(),
            source,
        }
        .into_diagnostic()
    })?;
    let metadata_hash = blake3::hash(&metadata_bytes).to_hex().to_string();
    let decoded = metadata::decode(&manifest, &metadata_bytes)
        .map_err(NodeWorkspaceError::into_diagnostic)?;
    if decoded.version != NODE_METADATA_VERSION {
        return Err(NodeWorkspaceError::UnsupportedVersion {
            path: manifest,
            version: decoded.version,
        }
        .into_diagnostic());
    }
    let node_bytes = fs::read(node_path(root))
        .context("failed to read node-root node.toml; configure an entry first")?;
    let launch_hash = blake3::hash(&node_bytes).to_hex().to_string();
    let node_text = std::str::from_utf8(&node_bytes).context("node.toml is not UTF-8")?;
    let config = decode_node_with_overrides(node_text, overrides)?;
    Ok(NodeConfigSnapshot {
        metadata: decoded,
        config,
        revision: ConfigurationRevision {
            metadata_hash,
            launch_hash,
        },
    })
}

/// Reads the current node registration and `node.toml` revision under a shared [`WorkspaceLock`].
pub fn read_revision(root: &Path) -> Result<ConfigurationRevision> {
    let lock = WorkspaceLock::acquire_read(root)?;
    read_revision_locked(root, &lock)
}

/// Reads raw `<meta_dir>/node.json` and `node.toml` hashes while the caller holds [`WorkspaceLock`].
pub fn read_revision_locked(root: &Path, lock: &WorkspaceLock) -> Result<ConfigurationRevision> {
    lock.ensure_held_for(root, "reading node configuration revision")?;
    WorkspaceLock::require_clean(root)?;
    let manifest = crate::config::layout::current().meta_path(root, "node.json");
    let metadata = fs::read(&manifest)
        .with_context(|| format!("failed to read node registration {manifest:?}"))?;
    let node_toml = fs::read(node_path(root))
        .context("failed to read node-root node.toml; configure an entry first")?;
    Ok(ConfigurationRevision {
        metadata_hash: blake3::hash(&metadata).to_hex().to_string(),
        launch_hash: blake3::hash(&node_toml).to_hex().to_string(),
    })
}

/// Reads only `process.workingDirectory` from `node.toml` when present, returning `Ok(None)` if
/// `node.toml` does not exist yet or leaves `workingDirectory` unset.
pub fn read_working_directory(root: &Path) -> Result<Option<String>> {
    let path = node_path(root);
    let Some(text) =
        crate::local::managed::toml_editor::file::read_optional_toml(&path, "node.toml")?
    else {
        return Ok(None);
    };
    let config = decode_node_unvalidated(&text)?;
    config.process.validate("node").context("invalid node.toml")?;
    Ok(config.process.working_directory)
}

/// Reads and validates `<root>/node.toml` when present using Host-configured auto-restart
/// defaults, returning `Ok(None)` if `node.toml` does not exist yet.
pub fn read_optional_node_with_defaults(
    root: &Path,
    restart_defaults: &crate::local::managed::process::RestartDefaultsConfig,
) -> Result<Option<NodeConfig>> {
    let path = node_path(root);
    let Some(text) =
        crate::local::managed::toml_editor::file::read_optional_toml(&path, "node.toml")?
    else {
        return Ok(None);
    };
    Ok(Some(decode_node_with_defaults(&text, restart_defaults)?))
}

/// Deterministically reads a cold-state Velocity node's configured listening port under a shared
/// [`WorkspaceLock`], consulting `node.toml` CLI options first and falling back to
/// `<workingDirectory>/velocity.toml` `bind` without guessing defaults.
pub fn read_configured_port(root: &Path) -> Result<ConfiguredPort> {
    let root = fs::canonicalize(root).context("failed to resolve node directory")?;
    let _lock = WorkspaceLock::acquire_read(&root)?;
    let text = crate::local::managed::toml_editor::file::read_existing_toml(
        &node_path(&root),
        "node.toml",
    )
    .context("failed to read node-root node.toml; configure an entry first")?;
    let config = decode_node(&text)?;
    match velocity_argument_port(config.proxy.port, &config.proxy.extra_arguments) {
        ArgumentPort::Specified(port) => Ok(ConfiguredPort::Port(port)),
        ArgumentPort::Unknown => Ok(ConfiguredPort::Unknown),
        ArgumentPort::NotSpecified => {
            let working_dir = root.join(config.process.working_directory.as_deref().unwrap_or("."));
            crate::local::node::velocity_toml::read_configured_bind_port(&working_dir)
        }
    }
}

/// Decodes and validates a `node.toml` document; comments never become settings.
pub fn decode_node(text: &str) -> Result<NodeConfig> {
    decode_node_with_defaults(
        text,
        &crate::local::managed::process::RestartDefaultsConfig::default(),
    )
}

fn ensure_node_version(version: u32) -> Result<()> {
    ensure!(version == 1, "unsupported node.toml version {version}");
    Ok(())
}

fn decode_node_raw(text: &str) -> Result<NodeConfig> {
    toml::from_str(text).context("invalid node.toml")
}

fn decode_node_unvalidated(text: &str) -> Result<NodeConfig> {
    let value = decode_node_raw(text)?;
    ensure_node_version(value.version).context("invalid node.toml")?;
    Ok(value)
}

/// Decodes and validates a `node.toml` document using Host-configured auto-restart defaults.
pub fn decode_node_with_defaults(
    text: &str,
    restart_defaults: &crate::local::managed::process::RestartDefaultsConfig,
) -> Result<NodeConfig> {
    let value = decode_node_raw(text)?;
    value
        .validate_with_defaults(restart_defaults)
        .context("invalid node.toml")?;
    Ok(value)
}

/// Applies launch-only or initialization overrides before validating the effective `node.toml`.
pub fn decode_node_with_overrides(text: &str, overrides: &NodeOverrides) -> Result<NodeConfig> {
    let mut value = decode_node_raw(text)?;
    overrides.apply(&mut value)?;
    value.validate().context("invalid node.toml")?;
    Ok(value)
}

impl NodeConfig {
    /// Validates all structural, JVM, proxy, and Velocity-specific auto-restart constraints.
    pub fn validate(&self) -> Result<()> {
        self.validate_with_defaults(
            &crate::local::managed::process::RestartDefaultsConfig::default(),
        )
    }

    /// Validates all constraints using Host-configured auto-restart defaults.
    pub fn validate_with_defaults(
        &self,
        restart_defaults: &crate::local::managed::process::RestartDefaultsConfig,
    ) -> Result<()> {
        ensure_node_version(self.version)?;
        if let Some(executable) = &self.java.executable {
            nonempty(executable, "java.executable")?;
        }
        self.entry.validate()?;
        self.process.validate("node")?;
        for (field, value) in [
            ("jvm.initialHeap", self.jvm.initial_heap.as_deref()),
            ("jvm.maximumHeap", self.jvm.maximum_heap.as_deref()),
            ("jvm.maxDirectMemory", self.jvm.max_direct_memory.as_deref()),
        ] {
            if let Some(value) = value {
                nonempty(value, field)?;
            }
        }
        command::validate_jvm(&self.jvm.extra_arguments)?;
        ensure!(
            self.jvm
                .extra_arguments
                .iter()
                .any(|argument| argument == "--disable-@files")
                || !self
                    .entry
                    .arguments()
                    .iter()
                    .any(|argument| argument.starts_with('@')),
            "live Java @argument files are forbidden in the configured entry"
        );
        if let Some(port) = self.proxy.port {
            ensure!(port >= 1, "proxy.port must be between 1 and 65535");
        }
        validate_arguments(&self.proxy.extra_arguments)?;
        if let Some(auth) = &self.authlib_injector {
            auth.validate()?;
            auth.validate_properties(&self.jvm.extra_arguments)?;
        }
        self.restart_on.validate_with_defaults(restart_defaults)?;
        for (index, rule) in self.restart_on.rules.iter().enumerate() {
            let matchers = match &rule.mode {
                RestartMode::Simple(simple) => Some(&simple.exit_type.0),
                RestartMode::Backoff(backoff) => Some(&backoff.exit_type.0),
                RestartMode::Custom(_) => None,
            };
            if let Some(matchers) = matchers {
                for matcher in matchers {
                    if !NODE_ALLOWED_EXIT_MATCHERS.contains(matcher) {
                        let valid = NODE_ALLOWED_EXIT_MATCHER_NAMES
                            .iter()
                            .map(|name| format!("{name:?}"))
                            .collect::<Vec<_>>()
                            .join(", ");
                        anyhow::bail!(
                            "restart_on rule {} uses exit_type {:?}, which is not supported for Velocity nodes (valid matchers: {valid})",
                            rule.display_name(index),
                            matcher.as_str()
                        );
                    }
                }
            }
        }
        if let Some(cluster) = &self.cluster {
            cluster.validate()?;
        }
        Ok(())
    }

    /// Generates ordered JVM arguments strictly from explicitly configured fields;
    /// omitted fields emit nothing.
    pub fn jvm_arguments(&self) -> Vec<String> {
        let mut result = Vec::new();
        if let Some(value) = &self.jvm.initial_heap {
            result.push(format!("-Xms{value}"));
        }
        if let Some(value) = &self.jvm.maximum_heap {
            result.push(format!("-Xmx{value}"));
        }
        if let Some(value) = &self.jvm.max_direct_memory {
            result.push(format!("-XX:MaxDirectMemorySize={value}"));
        }
        if let Some(collector) = self.jvm.collector {
            result.push(format!("-XX:+{}", collector.flag()));
        }
        if let Some(pre_touch) = self.jvm.always_pre_touch {
            result.push(format!(
                "-XX:{}AlwaysPreTouch",
                if pre_touch { '+' } else { '-' }
            ));
        }
        result.extend(self.jvm.extra_arguments.iter().cloned());
        result
    }

    /// Generates ordered Velocity CLI arguments strictly from explicitly configured fields;
    /// omitted fields emit nothing.
    pub fn proxy_arguments(&self) -> Vec<String> {
        let mut result = Vec::new();
        if let Some(port) = self.proxy.port {
            result.extend(["--port".to_owned(), port.to_string()]);
        }
        result.extend(self.proxy.extra_arguments.iter().cloned());
        result
    }
}

#[cfg(test)]
mod tests;
