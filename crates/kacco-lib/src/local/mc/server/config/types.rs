//! Strict version-one launch and tuning schemas; decoding is owned by the config facade.

use kacco_macros::ConfigFields;
use serde::{Deserialize, Serialize};

pub use crate::local::java::command::JavaEntry;
pub use crate::local::managed::jvm::{Arguments, Collector, Java, Platform, Process};
use crate::local::managed::restart::RestartPolicy;

/// Fixed process structure; loader identity remains exclusively in server metadata.
/// # Implementations
/// - [`Self::validate`], [`Self::encode`]: launch structure validation and encoding in the configuration module.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LaunchConfig {
    #[serde(default = "version")]
    pub version: u32,
    pub platform: Option<Platform>,
    #[serde(default)]
    pub process: Process,
    #[serde(default)]
    pub jvm: Arguments,
    pub entry: JavaEntry,
    #[serde(default)]
    pub application: Arguments,
}

/// User settings. Missing fields never activate defaults or generate tuning flags.
/// # Implementations
/// - [`Self::default`]: empty explicit configuration.
/// - [`Self::validate`], [`Self::jvm_arguments`], [`Self::server_arguments`]: argument generation in the configuration module.
#[derive(Debug, Clone, Serialize, Deserialize, ConfigFields)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServerConfig {
    #[serde(default = "version")]
    pub version: u32,
    #[config(nested)]
    pub java: Java,
    #[serde(default)]
    #[config(nested)]
    pub jvm: Jvm,
    #[serde(default)]
    #[config(nested)]
    pub server: Server,
    #[serde(default)]
    #[config(nested)]
    pub application: Arguments,
    #[serde(default, rename = "authlib-injector")]
    #[config(nested)]
    pub authlib_injector: Option<super::AuthlibInjector>,
    #[serde(
        default,
        rename = "restart_on",
        skip_serializing_if = "RestartPolicy::is_empty"
    )]
    #[config(skip)]
    pub restart_on: RestartPolicy,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            version: 1,
            java: Java::default(),
            jvm: Jvm::default(),
            server: Server::default(),
            application: Arguments::default(),
            authlib_injector: None,
            restart_on: RestartPolicy::default(),
        }
    }
}

/// JVM tuning with structured settings followed by one ordered extra-argument region.
#[derive(Debug, Default, Clone, Serialize, Deserialize, ConfigFields)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Jvm {
    pub thread_stack: Option<String>,
    #[serde(default)]
    #[config(nested)]
    pub heap: Heap,
    #[serde(default)]
    #[config(nested)]
    pub metaspace: Metaspace,
    #[serde(default)]
    #[config(nested)]
    pub direct: Direct,
    #[serde(default)]
    #[config(nested)]
    pub code_cache: CodeCache,
    #[serde(default)]
    #[config(nested)]
    pub gc: Gc,
    #[serde(default)]
    #[config(nested)]
    pub memory: Memory,
    #[serde(default)]
    /// Additional JVM arguments appended after structured settings, in their supplied order.
    #[config(command = "extra", command_short = 'E')]
    pub extra_arguments: Vec<String>,
}

/// Heap sizes and ergonomics percentages; MinRAMPercentage is not an initial heap.
#[derive(Debug, Default, Clone, Serialize, Deserialize, ConfigFields)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Heap {
    pub initial: Option<String>,
    pub maximum: Option<String>,
    pub young: Option<String>,
    #[serde(rename = "maximumRAM")]
    pub maximum_ram: Option<String>,
    pub initial_percentage: Option<f64>,
    pub minimum_percentage: Option<f64>,
    pub maximum_percentage: Option<f64>,
}

/// Metaspace thresholds and limits, separate from heap memory.
#[derive(Debug, Default, Clone, Serialize, Deserialize, ConfigFields)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Metaspace {
    pub initial: Option<String>,
    pub maximum: Option<String>,
    pub compressed_class_space: Option<String>,
}

/// Direct-buffer memory limit.
#[derive(Debug, Default, Clone, Serialize, Deserialize, ConfigFields)]
#[serde(deny_unknown_fields)]
pub struct Direct {
    pub maximum: Option<String>,
}

/// Initial and reserved JIT code-cache sizes.
#[derive(Debug, Default, Clone, Serialize, Deserialize, ConfigFields)]
#[serde(deny_unknown_fields)]
pub struct CodeCache {
    pub initial: Option<String>,
    pub maximum: Option<String>,
}

/// Explicit collector and collector-dependent tuning. Omission keeps JVM ergonomics.
#[derive(Debug, Default, Clone, Serialize, Deserialize, ConfigFields)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Gc {
    /// Garbage collector used by the JVM.
    #[config(command = "gc", command_short = 'G')]
    pub collector: Option<Collector>,
    pub max_pause_millis: Option<u32>,
    pub parallel_threads: Option<u32>,
    pub concurrent_threads: Option<u32>,
    pub disable_explicit: Option<bool>,
    pub explicit_concurrent: Option<bool>,
    pub string_deduplication: Option<bool>,
    #[serde(default)]
    #[config(nested)]
    pub g1: G1,
}

/// G1 tuning does not implicitly select G1.
#[derive(Debug, Default, Clone, Serialize, Deserialize, ConfigFields)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct G1 {
    pub region_size: Option<String>,
    pub reserve_percentage: Option<u32>,
    pub initiating_occupancy_percentage: Option<u32>,
}

/// Memory allocation and page behavior flags.
#[derive(Debug, Default, Clone, Serialize, Deserialize, ConfigFields)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Memory {
    pub pre_touch: Option<bool>,
    pub large_pages: Option<bool>,
}

/// Minecraft launch overrides; server.properties is never read or changed here.
#[derive(Debug, Default, Clone, Serialize, Deserialize, ConfigFields)]
#[serde(deny_unknown_fields)]
pub struct Server {
    pub nogui: Option<bool>,
    /// Port on which the Minecraft server listens.
    #[config(name = "port", command = "port", command_short = 'p')]
    pub port: Option<u16>,
    /// World directory loaded by the Minecraft server.
    #[config(command = "world")]
    pub world: Option<String>,
}

fn version() -> u32 {
    1
}
