//! Domain-neutral `[cluster]` configuration schema and static validation for Velocity `node.toml`.
//!
//! Declares managed local child workspaces (by path and mandatory port policy) and external
//! endpoints without coupling `local::node` to `local::mc::server`.

use std::{
    collections::BTreeMap,
    fmt,
    net::{IpAddr, SocketAddr},
    num::NonZeroU16,
};

use anyhow::{Result, bail, ensure};
use kacco_lib_macros::ConfigSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::local::managed::{
    jvm::nonempty,
    process::{PortSet, parse_nonzero_port},
};

/// Default connection host written into Velocity `[servers]` for managed local children.
pub const DEFAULT_CLUSTER_HOST: &str = "127.0.0.1";

/// Declarative single-hop Velocity cluster topology and default policies (`[cluster]` in `node.toml`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, ConfigSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClusterConfig {
    /// Default port pool used by managed servers configured with `port = "auto"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port_range: Option<PortSet>,
    /// Default auto-start behavior for stopped managed servers (`true` when omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_start: Option<bool>,
    /// Default authlib-injector `apiUrl` override behavior for managed servers (`false` when omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub override_auth: Option<bool>,
    /// Default stop policy applied when the parent Velocity node shuts down gracefully (`owned` when omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_stop: Option<OnStopPolicy>,
    /// Default host written into Velocity `[servers]` for managed children (`"127.0.0.1"` when omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Optional explicit `[servers].try` fallback order; omitted preserves existing `velocity.toml` order.
    #[serde(default, rename = "try", skip_serializing_if = "Option::is_none")]
    pub try_order: Option<Vec<String>>,
    /// Direct cluster backend servers keyed by Velocity route name.
    #[serde(default)]
    pub servers: BTreeMap<String, ClusterServerEntry>,
}

impl ClusterConfig {
    /// Returns the effective cluster-wide `autoStart` default (`true` when omitted).
    pub fn default_auto_start(&self) -> bool {
        self.auto_start.unwrap_or(true)
    }

    /// Returns the effective cluster-wide `overrideAuth` default (`false` when omitted).
    pub fn default_override_auth(&self) -> bool {
        self.override_auth.unwrap_or(false)
    }

    /// Returns the effective cluster-wide `onStop` default ([`OnStopPolicy::Owned`] when omitted).
    pub fn default_on_stop(&self) -> OnStopPolicy {
        self.on_stop.unwrap_or_default()
    }

    /// Returns the effective cluster-wide target `host` (`"127.0.0.1"` when omitted).
    pub fn default_host(&self) -> &str {
        self.host.as_deref().unwrap_or(DEFAULT_CLUSTER_HOST)
    }

    /// Resolves the effective `autoStart` setting for `server` (server override > cluster default).
    pub fn effective_auto_start(&self, server: &ManagedClusterServer) -> bool {
        server.auto_start.unwrap_or_else(|| self.default_auto_start())
    }

    /// Resolves the effective `overrideAuth` setting for `server` (server override > cluster default).
    pub fn effective_override_auth(&self, server: &ManagedClusterServer) -> bool {
        server
            .override_auth
            .unwrap_or_else(|| self.default_override_auth())
    }

    /// Resolves the effective `onStop` policy for `server` (server override > cluster default).
    pub fn effective_on_stop(&self, server: &ManagedClusterServer) -> OnStopPolicy {
        server.on_stop.unwrap_or_else(|| self.default_on_stop())
    }

    /// Resolves the effective connection `host` for `server` (server override > cluster default).
    pub fn effective_host<'a>(&'a self, server: &'a ManagedClusterServer) -> &'a str {
        server.host.as_deref().unwrap_or_else(|| self.default_host())
    }

    /// Resolves the effective `portRange` for `server` (server override > cluster default).
    pub fn effective_port_range<'a>(&'a self, server: &'a ManagedClusterServer) -> Option<&'a PortSet> {
        server.port_range.as_ref().or(self.port_range.as_ref())
    }

    /// Validates route keys, host/address formats, `port = "auto"` port pools, and `try` references.
    pub fn validate(&self) -> Result<()> {
        if let Some(range) = &self.port_range {
            ensure!(!range.is_empty(), "cluster.portRange must not be empty");
        }
        if let Some(host) = &self.host {
            validate_cluster_host(host, "cluster.host")?;
        }

        let mut seen_routes: BTreeMap<String, &str> = BTreeMap::new();
        for (route, entry) in &self.servers {
            validate_route_key(route)?;
            let lower = route.to_ascii_lowercase();
            if let Some(existing) = seen_routes.insert(lower, route.as_str()) {
                bail!(
                    "cluster.servers contains route keys {existing:?} and {route:?} that differ only by ASCII case"
                );
            }

            match entry {
                ClusterServerEntry::Managed(server) => {
                    nonempty(&server.path, &format!("cluster.servers.{route}.path"))?;
                    if let Some(host) = &server.host {
                        validate_cluster_host(host, &format!("cluster.servers.{route}.host"))?;
                    }
                    if let Some(range) = &server.port_range {
                        ensure!(
                            !range.is_empty(),
                            "cluster.servers.{route}.portRange must not be empty"
                        );
                    }
                    if server.port == ClusterPortPolicy::Auto {
                        let effective = self.effective_port_range(server);
                        ensure!(
                            effective.is_some_and(|range| !range.is_empty()),
                            "cluster.servers.{route} uses port = \"auto\" but no non-empty portRange is configured on the server or [cluster]"
                        );
                    }
                }
                ClusterServerEntry::External(server) => {
                    validate_external_address(
                        &server.address,
                        &format!("cluster.servers.{route}.address"),
                    )?;
                }
            }
        }

        if let Some(try_order) = &self.try_order {
            for target in try_order {
                ensure!(
                    !target.is_empty(),
                    "cluster.try must not contain empty server names"
                );
                ensure!(
                    self.servers.contains_key(target),
                    "cluster.try references unknown server {target:?} (not declared in [cluster.servers])"
                );
            }
        }

        Ok(())
    }
}

/// Action taken on a direct managed child server when the parent Velocity node stops gracefully.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ConfigSchema)]
#[serde(rename_all = "lowercase")]
pub enum OnStopPolicy {
    /// Leave the child running untouched.
    Keep,
    /// Stop the child only if this parent Velocity run spawned it.
    #[default]
    Owned,
    /// Stop the child whenever it is running, regardless of who started it.
    Always,
}

impl fmt::Display for OnStopPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Keep => "keep",
            Self::Owned => "owned",
            Self::Always => "always",
        })
    }
}

/// Mandatory port resolution policy for a managed cluster child server (no implicit default).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClusterPortPolicy {
    /// Reuse a running child's port or start using the child's own static configured port.
    Inherit,
    /// Reuse a running child's port or allocate an unused port from the effective [`PortSet`].
    Auto,
    /// Require or launch the child on an explicit non-zero port (`1..=65535`).
    Fixed(NonZeroU16),
}

impl fmt::Display for ClusterPortPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inherit => f.write_str("inherit"),
            Self::Auto => f.write_str("auto"),
            Self::Fixed(port) => write!(f, "{port}"),
        }
    }
}

impl Serialize for ClusterPortPolicy {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Inherit => serializer.serialize_str("inherit"),
            Self::Auto => serializer.serialize_str("auto"),
            Self::Fixed(port) => serializer.serialize_u16(port.get()),
        }
    }
}

impl<'de> Deserialize<'de> for ClusterPortPolicy {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PortPolicyVisitor;

        impl de::Visitor<'_> for PortPolicyVisitor {
            type Value = ClusterPortPolicy;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("\"inherit\", \"auto\", or a port integer in 1..=65535")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                match value {
                    "inherit" => Ok(ClusterPortPolicy::Inherit),
                    "auto" => Ok(ClusterPortPolicy::Auto),
                    other => Err(E::custom(format!(
                        "invalid cluster server port {other:?} (expected \"inherit\", \"auto\", or an integer in 1..=65535)"
                    ))),
                }
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                parse_fixed_port_policy(value)
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
                parse_fixed_port_policy(value)
            }
        }

        fn parse_fixed_port_policy<T, E>(value: T) -> Result<ClusterPortPolicy, E>
        where
            T: Copy + fmt::Display + TryInto<u16>,
            E: de::Error,
        {
            let port = value
                .try_into()
                .ok()
                .and_then(NonZeroU16::new)
                .ok_or_else(|| {
                    E::custom(format!("cluster server port {value} must be in 1..=65535"))
                })?;
            Ok(ClusterPortPolicy::Fixed(port))
        }

        deserializer.deserialize_any(PortPolicyVisitor)
    }
}

/// Entry in `[cluster.servers]`: either a local `mcpm`-managed workspace or an external address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClusterServerEntry {
    Managed(ManagedClusterServer),
    External(ExternalClusterServer),
}

impl Serialize for ClusterServerEntry {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Managed(server) => server.serialize(serializer),
            Self::External(server) => server.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ClusterServerEntry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct RawClusterServerEntry {
            path: Option<String>,
            port: Option<ClusterPortPolicy>,
            auto_start: Option<bool>,
            override_auth: Option<bool>,
            on_stop: Option<OnStopPolicy>,
            host: Option<String>,
            port_range: Option<PortSet>,
            address: Option<String>,
        }

        let raw = RawClusterServerEntry::deserialize(deserializer)?;
        let has_managed_fields = raw.path.is_some()
            || raw.port.is_some()
            || raw.auto_start.is_some()
            || raw.override_auth.is_some()
            || raw.on_stop.is_some()
            || raw.host.is_some()
            || raw.port_range.is_some();

        if let Some(address) = raw.address {
            if has_managed_fields {
                return Err(de::Error::custom(
                    "external cluster server with `address` cannot also set managed server fields (path, port, autoStart, overrideAuth, onStop, host, portRange)",
                ));
            }
            return Ok(Self::External(ExternalClusterServer { address }));
        }

        let Some(path) = raw.path else {
            return Err(de::Error::custom(
                "cluster server entry must specify either `path` + `port` (managed) or `address` (external)",
            ));
        };
        let Some(port) = raw.port else {
            return Err(de::Error::custom(
                "managed cluster server requires explicit `port` (\"inherit\", \"auto\", or 1..=65535)",
            ));
        };

        Ok(Self::Managed(ManagedClusterServer {
            path,
            port,
            auto_start: raw.auto_start,
            override_auth: raw.override_auth,
            on_stop: raw.on_stop,
            host: raw.host,
            port_range: raw.port_range,
        }))
    }
}

/// Local `mcpm`-managed backend workspace (either a Minecraft Server or a nested Velocity Node).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ConfigSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManagedClusterServer {
    /// Path to the local child workspace (relative paths resolve against the parent node root).
    pub path: String,
    /// Mandatory port policy (`"inherit"`, `"auto"`, or `1..=65535`).
    pub port: ClusterPortPolicy,
    /// Override cluster `autoStart` policy for this managed child server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_start: Option<bool>,
    /// Override cluster `overrideAuth` policy for this managed child server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub override_auth: Option<bool>,
    /// Override cluster `onStop` policy for this managed child server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_stop: Option<OnStopPolicy>,
    /// Override cluster target `host` written into Velocity `[servers]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Override cluster `portRange` used when `port = "auto"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port_range: Option<PortSet>,
}

/// Unmanaged external Velocity backend endpoint (`host:port` or `[ipv6]:port`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ConfigSchema)]
#[serde(deny_unknown_fields)]
pub struct ExternalClusterServer {
    /// External backend endpoint in `host:port` or `[ipv6]:port` format.
    pub address: String,
}

/// Validates a Velocity `[servers]` route key: non-empty, no whitespace/NUL/path separators,
/// and not reserved (`try`, `root`).
pub(crate) fn validate_route_key(route: &str) -> Result<()> {
    ensure!(!route.is_empty(), "cluster server route key must not be empty");
    ensure!(
        !route.contains('\0') && !route.chars().any(char::is_whitespace),
        "cluster server route key {route:?} must not contain whitespace or NUL"
    );
    ensure!(
        !route.contains('/') && !route.contains('\\'),
        "cluster server route key {route:?} must not contain `/` or `\\`"
    );
    ensure!(
        !route.eq_ignore_ascii_case("try"),
        "cluster server route key {route:?} is reserved by Velocity (`try`)"
    );
    ensure!(
        !route.eq_ignore_ascii_case("root"),
        "cluster server route key {route:?} is reserved by mcpm (`root`)"
    );
    Ok(())
}

fn validate_cluster_host(host: &str, field: &str) -> Result<()> {
    ensure!(
        !host.is_empty() && !host.contains('\0') && !host.chars().any(char::is_whitespace),
        "{field} must be non-empty and contain no whitespace or NUL"
    );
    ensure!(
        !host.contains('[') && !host.contains(']'),
        "{field} ({host:?}) must not include brackets; IPv6 literals are bracketed automatically"
    );
    if host.contains(':') {
        ensure!(
            host.parse::<IpAddr>().is_ok(),
            "{field} ({host:?}) must be a hostname or IP literal without a port suffix"
        );
    }
    Ok(())
}

fn validate_external_address(address: &str, field: &str) -> Result<()> {
    ensure!(
        !address.is_empty()
            && !address.contains('\0')
            && !address.chars().any(char::is_whitespace),
        "{field} must be a non-empty host:port or [ipv6]:port endpoint without whitespace or NUL"
    );
    if address.starts_with('[') {
        let parsed = address.parse::<SocketAddr>().ok().filter(|addr| addr.port() > 0);
        ensure!(
            parsed.is_some(),
            "{field} ({address:?}) must be a valid [ipv6]:port address with port in 1..=65535"
        );
        return Ok(());
    }
    let Some((host, port_str)) = address.split_once(':') else {
        bail!("{field} ({address:?}) must be formatted as host:port or [ipv6]:port");
    };
    ensure!(
        !host.is_empty()
            && !host.contains('[')
            && !host.contains(']')
            && !port_str.contains(':')
            && parse_nonzero_port(port_str).is_some(),
        "{field} ({address:?}) must be a valid host:port or [ipv6]:port address with port in 1..=65535"
    );
    Ok(())
}
