//! Strongly-typed Host operations for reading, querying, mutating, validating, and introspecting
//! Minecraft Server (`conf.toml`, `launch.toml`, `server.properties`) and Velocity Node
//! (`node.toml`, `velocity.toml`) workspace configurations.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use kacco_lib::local::{
    managed::{journal::WorkspaceLock, schema::ConfigSchema},
    mc::server::{config as server_config, properties},
    node::{config as node_config, velocity_toml},
};

use crate::workspace::{self, HostDomain};

mod model;
mod mutate;
mod read;
mod schema;
mod validate;

pub use model::*;
pub use mutate::Mutate;
pub use read::{Get, Path as ConfigPath, Show};
pub use schema::Schema;
pub use validate::Validate;

macro_rules! define_resolved_config_targets {
    ($($variant:ident => ($domain:expr, $target:expr)),+ $(,)?) => {
        /// Validated `(HostDomain, ConfigTarget)` pair identifying one concrete workspace config file.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum ResolvedConfigTarget {
            $($variant),+
        }

        impl ResolvedConfigTarget {
            /// Exhaustive list of all supported concrete configuration targets in canonical display order.
            const ALL: &[Self] = &[$(Self::$variant),+];

            /// Canonical `(domain, target)` pair for each concrete configuration file.
            ///
            /// Single source of truth for [`Self::resolve`], [`Self::all_for_domain`],
            /// [`Self::domain`], and [`Self::target`].
            const fn descriptor(self) -> (HostDomain, ConfigTarget) {
                match self {
                    $(Self::$variant => ($domain, $target)),+
                }
            }
        }
    };
}

define_resolved_config_targets!(
    ServerConf => (HostDomain::Server, ConfigTarget::Conf),
    ServerLaunch => (HostDomain::Server, ConfigTarget::Launch),
    ServerProperties => (HostDomain::Server, ConfigTarget::Server),
    NodeConf => (HostDomain::Node, ConfigTarget::Conf),
    NodeVelocity => (HostDomain::Node, ConfigTarget::Velocity),
);

impl ResolvedConfigTarget {

    /// Resolves and validates `(domain, target)` against [`Self::ALL`] and [`Self::descriptor`].
    pub(crate) fn resolve(domain: HostDomain, target: ConfigTarget) -> Result<Self> {
        if let Some(&resolved) = Self::ALL
            .iter()
            .find(|resolved| resolved.descriptor() == (domain, target))
        {
            return Ok(resolved);
        }
        match Self::ALL
            .iter()
            .copied()
            .find(|resolved| resolved.target() == target)
        {
            Some(owner) => bail!(
                "configuration target `{}` (`{}`) is only supported for {} workspaces, not {} workspaces",
                target.as_str(),
                owner.filename(),
                owner.domain().label(),
                domain.label(),
            ),
            None => bail!(
                "configuration target `{}` is not supported for {} workspaces",
                target.as_str(),
                domain.label(),
            ),
        }
    }

    /// Returns all targets belonging to `domain` in canonical display order, derived directly
    /// from [`Self::ALL`] and [`Self::descriptor`].
    pub(crate) fn all_for_domain(domain: HostDomain) -> Vec<Self> {
        Self::ALL
            .iter()
            .copied()
            .filter(|resolved| resolved.domain() == domain)
            .collect()
    }

    pub(crate) const fn domain(self) -> HostDomain {
        self.descriptor().0
    }

    pub(crate) const fn target(self) -> ConfigTarget {
        self.descriptor().1
    }

    pub(crate) const fn filename(self) -> &'static str {
        match self {
            Self::ServerConf => "conf.toml",
            Self::ServerLaunch => "launch.toml",
            Self::ServerProperties => "server.properties",
            Self::NodeConf => "node.toml",
            Self::NodeVelocity => "velocity.toml",
        }
    }

    /// Returns `true` for external runtime config files that may legitimately be absent before
    /// first boot (`server.properties` and `velocity.toml`).
    pub(crate) const fn is_optional_external(self) -> bool {
        matches!(self, Self::ServerProperties | Self::NodeVelocity)
    }

    /// Returns the configuration schema descriptor for this concrete target.
    pub(crate) fn schema(self) -> ConfigSchema {
        match self {
            Self::ServerConf => server_config::schema::conf_schema(),
            Self::ServerLaunch => server_config::schema::launch_schema(),
            Self::ServerProperties => properties::schema(),
            Self::NodeConf => node_config::schema::node_schema(),
            Self::NodeVelocity => velocity_toml::schema(),
        }
    }

    /// Resolves the physical path of this configuration target inside `root` while the caller
    /// holds [`WorkspaceLock`].
    pub(crate) fn resolve_path_locked(self, root: &Path, lock: &WorkspaceLock) -> Result<PathBuf> {
        match self {
            Self::ServerConf => Ok(server_config::conf_path(root)),
            Self::ServerLaunch => Ok(server_config::launch_path(root)),
            Self::ServerProperties => properties::resolve_properties_path_locked(root, lock),
            Self::NodeConf => Ok(node_config::node_path(root)),
            Self::NodeVelocity => velocity_toml::edit::resolve_velocity_path_locked(root, lock),
        }
    }

    /// Resolves the physical path of this configuration target inside `root` under a shared
    /// [`WorkspaceLock`].
    pub(crate) fn resolve_path(self, root: &Path) -> Result<PathBuf> {
        let lock = WorkspaceLock::acquire_read(root)?;
        self.resolve_path_locked(root, &lock)
    }

    /// Atomically resolves this target's physical path and checks whether it exists under one
    /// shared [`WorkspaceLock`].
    pub(crate) fn inspect_path(self, root: &Path) -> Result<(PathBuf, bool)> {
        let lock = WorkspaceLock::acquire_read(root)?;
        let file = self.resolve_path_locked(root, &lock)?;
        let exists = match std::fs::symlink_metadata(&file) {
            Ok(_) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("failed to inspect configuration path {file:?}"));
            }
        };
        Ok((file, exists))
    }
}

/// Canonicalizes `server`, resolves its [`HostDomain`], verifies current workspace metadata
/// version, and validates `target` into a [`ResolvedConfigTarget`].
pub(crate) fn resolve_workspace_target(
    server: &Path,
    expected_domain: Option<HostDomain>,
    target: ConfigTarget,
) -> Result<(PathBuf, ResolvedConfigTarget)> {
    let root = std::fs::canonicalize(server).context("failed to resolve workspace root")?;
    let domain = workspace::resolve_host_domain(&root, expected_domain)?;
    workspace::require_current_for_domain(&root, domain)?;
    let resolved = ResolvedConfigTarget::resolve(domain, target)?;
    Ok((root, resolved))
}

#[cfg(test)]
mod tests {
    use kacco_exec::operation::Operation;
    use kacco_lib::local::{
        mc::server::{MinecraftServer, MinecraftServerMetadata},
        node::{NodeIdentity, NodeMetadata, NodeWorkspace},
    };

    use super::*;
    use crate::workspace::Writer;

    fn init_server_workspace(root: &Path) {
        let meta: MinecraftServerMetadata = serde_json::from_value(serde_json::json!({
            "version": 5,
            "minecraft_version": "1.21.1",
            "loader": { "type": "paper", "version": "1.21.1-1" },
        }))
        .unwrap();
        MinecraftServer::create(root, meta).unwrap();
        Writer::acquire(root).unwrap().mark_server().unwrap();
        std::fs::write(
            root.join("launch.toml"),
            "version = 1\n\n[entry]\ntype = \"jar\"\npath = \"server.jar\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("conf.toml"),
            "version = 1\n\n[java]\n\n[server]\nport = 25565\n",
        )
        .unwrap();
    }

    fn init_node_workspace(root: &Path) {
        let meta = NodeMetadata::new(NodeIdentity::Velocity {
            version: "3.4.0".into(),
            build: None,
        });
        NodeWorkspace::create(root, meta).unwrap();
        Writer::acquire(root).unwrap().mark_node().unwrap();
        std::fs::write(
            root.join("node.toml"),
            "version = 1\n\n[entry]\ntype = \"jar\"\npath = \"velocity.jar\"\n",
        )
        .unwrap();
    }

    #[tokio::test]
    async fn config_operations_end_to_end_and_domain_isolation() {
        // Verify all 6 operations register cleanly in the global registry.
        let _registry = crate::operations::registry().unwrap();

        let srv_dir = tempfile::tempdir().unwrap();
        init_server_workspace(srv_dir.path());

        // Server rejects `velocity` target.
        assert!(
            Show::run(ShowInput {
                server: srv_dir.path().to_path_buf(),
                expected_domain: None,
                target: ConfigTarget::Velocity,
                raw_file: false,
                show_secrets: false,
            })
            .await
            .is_err()
        );

        // Schema returns derived strict fields for conf.toml, including restart_on[] expansion.
        let schema = Schema::run(SchemaInput {
            server: srv_dir.path().to_path_buf(),
            expected_domain: Some(HostDomain::Server),
            target: ConfigTarget::Conf,
            prefix: Some("port".into()),
        })
        .await
        .unwrap();
        assert!(schema.strict);
        assert_eq!(schema.fields.len(), 1);
        assert_eq!(schema.fields[0].path, "server.port");

        let restart_schema = Schema::run(SchemaInput {
            server: srv_dir.path().to_path_buf(),
            expected_domain: Some(HostDomain::Server),
            target: ConfigTarget::Conf,
            prefix: Some("restart_on".into()),
        })
        .await
        .unwrap();
        assert_eq!(restart_schema.fields.len(), 15);
        assert_eq!(restart_schema.fields[0].path, "restart_on");
        let cond = restart_schema
            .fields
            .iter()
            .find(|f| f.path == "restart_on[].condition")
            .unwrap();
        assert!(cond.required);
        assert_eq!(cond.available_for.as_deref(), Some(&["custom".to_owned()][..]));
        let srv_exit = restart_schema
            .fields
            .iter()
            .find(|f| f.path == "restart_on[].exit_type")
            .unwrap();
        assert_eq!(
            srv_exit.available_for.as_deref(),
            Some(&["simple".to_owned(), "backoff".to_owned()][..])
        );
        let srv_exit_values = srv_exit.enum_values.as_ref().unwrap();
        assert!(srv_exit_values.iter().any(|v| v == "watchdog"));
        assert!(srv_exit_values.iter().any(|v| v == "other_crash"));

        // launch.toml entry schema reports required_for and available_for metadata.
        let entry_schema = Schema::run(SchemaInput {
            server: srv_dir.path().to_path_buf(),
            expected_domain: Some(HostDomain::Server),
            target: ConfigTarget::Launch,
            prefix: Some("entry".into()),
        })
        .await
        .unwrap();
        let main_class = entry_schema
            .fields
            .iter()
            .find(|f| f.path == "entry.mainClass")
            .unwrap();
        assert!(!main_class.required);
        assert_eq!(
            main_class.required_for.as_deref(),
            Some(&["class".to_owned()][..])
        );
        assert_eq!(
            main_class.available_for.as_deref(),
            Some(&["class".to_owned(), "module".to_owned()][..])
        );

        // Mutate + Get + Show round-trip.
        let mutated = Mutate::run(MutateInput {
            server: srv_dir.path().to_path_buf(),
            expected_domain: None,
            target: ConfigTarget::Conf,
            mutations: vec![ConfigMutation::Set {
                expr: "port=25580".into(),
                value_type: ValueTypeHint::Auto,
            }],
            create: false,
            force: false,
            dry_run: false,
            show_secrets: false,
        })
        .await
        .unwrap();
        assert!(mutated.changed);
        assert!(!mutated.running);

        let got = Get::run(GetInput {
            server: srv_dir.path().to_path_buf(),
            expected_domain: None,
            target: ConfigTarget::Conf,
            keys: vec!["port".into()],
            default: None,
        })
        .await
        .unwrap();
        assert_eq!(got.entries[0].key, "server.port");
        assert_eq!(got.entries[0].value, serde_json::json!(25580));

        // validate --all allows missing optional server.properties, while single-target rejects it.
        let all_valid = Validate::run(ValidateInput {
            server: srv_dir.path().to_path_buf(),
            expected_domain: None,
            target: None,
            all: true,
        })
        .await
        .unwrap();
        assert!(all_valid.valid);
        assert_eq!(all_valid.files.len(), 3);
        assert_eq!(all_valid.files[2].exists, Some(false));
        assert!(all_valid.files[2].valid);

        let single_missing = Validate::run(ValidateInput {
            server: srv_dir.path().to_path_buf(),
            expected_domain: None,
            target: Some(ConfigTarget::Server),
            all: false,
        })
        .await
        .unwrap();
        assert!(!single_missing.valid);

        // Node workspace rejects `launch` and `server` targets, accepts `conf` and `velocity`.
        let node_dir = tempfile::tempdir().unwrap();
        init_node_workspace(node_dir.path());
        for bad in [ConfigTarget::Launch, ConfigTarget::Server] {
            assert!(
                ConfigPath::run(PathInput {
                    server: node_dir.path().to_path_buf(),
                    expected_domain: Some(HostDomain::Node),
                    target: bad,
                })
                .await
                .is_err()
            );
        }
        let velocity_path = ConfigPath::run(PathInput {
            server: node_dir.path().to_path_buf(),
            expected_domain: Some(HostDomain::Node),
            target: ConfigTarget::Velocity,
        })
        .await
        .unwrap();
        assert!(!velocity_path.exists);
        assert!(velocity_path.file.ends_with("velocity.toml"));

        // Node schema narrows restart_on[].exit_type and matches wildcard cluster server paths.
        let node_exit = Schema::run(SchemaInput {
            server: node_dir.path().to_path_buf(),
            expected_domain: Some(HostDomain::Node),
            target: ConfigTarget::Conf,
            prefix: Some("restart_on[].exit_type".into()),
        })
        .await
        .unwrap();
        assert_eq!(node_exit.fields.len(), 1);
        let node_exit_values = node_exit.fields[0].enum_values.as_ref().unwrap();
        assert!(!node_exit_values.iter().any(|v| v == "watchdog"));
        assert!(!node_exit_values.iter().any(|v| v == "other_crash"));
        assert!(node_exit_values.iter().any(|v| v == "crash"));

        let cluster_port = Schema::run(SchemaInput {
            server: node_dir.path().to_path_buf(),
            expected_domain: Some(HostDomain::Node),
            target: ConfigTarget::Conf,
            prefix: Some("cluster.servers.lobby.port".into()),
        })
        .await
        .unwrap();
        assert_eq!(cluster_port.fields.len(), 1);
        assert_eq!(cluster_port.fields[0].path, "cluster.servers.*.port");
        assert_eq!(
            cluster_port.fields[0].available_for.as_deref(),
            Some(&["managed".to_owned()][..])
        );
    }
}
