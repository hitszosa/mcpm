//! Strict version-one schema for Velocity `node.toml` configuration.

use kacco_lib_macros::{ConfigFields, ConfigSchema};
use serde::{Deserialize, Serialize};

use super::ClusterConfig;
pub use crate::local::java::command::JavaEntry;
pub use crate::local::managed::authlib_injector::{AuthlibInjector, FeatureOption, JarPolicy};
pub use crate::local::managed::jvm::{Collector, Java, Platform, Process};
use crate::local::managed::restart::RestartPolicy;

/// Single-file managed configuration for a local Velocity node (`node.toml`).
/// Missing fields never activate defaults or generate implicit JVM/proxy flags.
///
/// # Implementations
/// - [`Self::with_entry`]: constructs a minimal configuration for a launcher entry.
/// - [`Self::validate`], [`Self::jvm_arguments`], [`Self::proxy_arguments`]: validation and argv
///   generation in the node configuration module.
#[derive(Debug, Clone, Serialize, Deserialize, ConfigFields, ConfigSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeConfig {
    /// Node configuration schema version (always 1).
    #[serde(default = "version")]
    #[schema(read_only)]
    pub version: u32,
    #[serde(default)]
    #[config(nested)]
    pub java: Java,
    #[config(skip)]
    pub entry: JavaEntry,
    #[serde(default)]
    #[config(skip)]
    pub process: Process,
    #[serde(default)]
    #[config(nested)]
    pub jvm: NodeJvm,
    #[serde(default)]
    #[config(nested)]
    pub proxy: NodeProxy,
    #[serde(
        default,
        rename = "authlib-injector",
        skip_serializing_if = "Option::is_none"
    )]
    #[config(nested)]
    pub authlib_injector: Option<AuthlibInjector>,
    /// Ordered conditional auto-restart rules (`[[restart_on]]`).
    #[serde(
        default,
        rename = "restart_on",
        skip_serializing_if = "RestartPolicy::is_empty"
    )]
    #[config(skip)]
    pub restart_on: RestartPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[config(skip)]
    pub cluster: Option<ClusterConfig>,
}

impl NodeConfig {
    /// Constructs a minimal v1 [`NodeConfig`] with only `entry` set and all optional settings empty.
    pub fn with_entry(entry: JavaEntry) -> Self {
        Self {
            version: 1,
            java: Java::default(),
            entry,
            process: Process::default(),
            jvm: NodeJvm::default(),
            proxy: NodeProxy::default(),
            authlib_injector: None,
            restart_on: RestartPolicy::default(),
            cluster: None,
        }
    }
}

/// Flat JVM settings tailored for Velocity / Netty proxy workloads.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, ConfigFields, ConfigSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeJvm {
    /// Initial JVM heap size (`-Xms`).
    pub initial_heap: Option<String>,
    /// Maximum JVM heap size (`-Xmx`).
    pub maximum_heap: Option<String>,
    /// Maximum direct-buffer memory (`-XX:MaxDirectMemorySize`).
    pub max_direct_memory: Option<String>,
    /// Garbage collector used by the JVM.
    #[config(command = "gc", command_short = 'G')]
    pub collector: Option<Collector>,
    /// Pre-touch all heap pages on startup (`-XX:+AlwaysPreTouch`).
    pub always_pre_touch: Option<bool>,
    #[serde(default)]
    /// Additional JVM arguments appended after structured settings, in their supplied order.
    #[config(command = "extra", command_short = 'E')]
    pub extra_arguments: Vec<String>,
}

/// Per-launch Velocity proxy CLI overrides (never modifies `velocity.toml`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, ConfigFields, ConfigSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeProxy {
    /// Port on which the Velocity proxy listens (1..=65535).
    #[config(name = "port", command = "port", command_short = 'p')]
    pub port: Option<u16>,
    /// Additional CLI arguments passed to the Velocity proxy.
    #[serde(default)]
    pub extra_arguments: Vec<String>,
}

fn version() -> u32 {
    1
}
