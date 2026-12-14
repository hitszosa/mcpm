//! Read-only inspector and lossless cluster route synchronizer for Velocity `velocity.toml` files.
//!
//! Read helpers extract `bind`, `player-info-forwarding-mode`, `forwarding-secret-file` existence
//! (strictly confined to the workspace root without reading secret bytes), and static `[servers]`
//! entries / `try` ordering while ignoring unrelated keys and comments.

use std::{
    collections::BTreeMap,
    fs, io,
    net::SocketAddr,
    num::NonZeroU16,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::local::managed::{
    process::{ConfiguredPort, parse_nonzero_port, resolve_working_dir_file},
    schema::ConfigSchema,
};

pub mod edit;
mod sync;
pub use sync::{
    CLUSTER_ROUTES_FILE, CLUSTER_ROUTES_VERSION, ClusterRoutesLedger, cluster_routes_path,
    format_host_port, inspect_initial_velocity_toml_bind_port, read_cluster_routes,
    sync_velocity_toml, sync_velocity_toml_locked, write_cluster_routes_locked,
};

/// Returns the non-strict dynamic schema descriptor for `velocity.toml`.
pub fn schema() -> ConfigSchema {
    ConfigSchema::dynamic()
}

/// Locates `<working_dir>/velocity.toml` strictly inside the Velocity node workspace root,
/// rejecting traversal, symlink escapes, reserved `.mcpm` paths, and non-regular targets.
pub fn velocity_toml_path_from_node(root: &Path, working_dir: Option<&str>) -> Result<PathBuf> {
    resolve_working_dir_file(root, working_dir, "velocity.toml")
}

/// Default secret filename used by Velocity when `forwarding-secret-file` is omitted.
pub const DEFAULT_FORWARDING_SECRET_FILE: &str = "forwarding.secret";

/// Result of reading `<working_dir>/velocity.toml` for informational inspection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VelocityTomlStatus {
    /// `velocity.toml` does not exist yet (expected before Velocity's first boot).
    Missing,
    /// `velocity.toml` exists but could not be read or parsed as valid TOML.
    Invalid { reason: String },
    /// `velocity.toml` was parsed and summarized cleanly.
    Loaded(VelocityTomlSummary),
}

/// Existence and workspace-boundary status of Velocity's `forwarding-secret-file`.
/// Secret file contents are never read or exposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForwardingSecretStatus {
    Present,
    Missing,
    OutsideWorkspace,
}

/// Static read-only summary extracted from `velocity.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VelocityTomlSummary {
    pub bind: Option<String>,
    pub bind_port: Option<NonZeroU16>,
    pub forwarding_mode: Option<String>,
    pub forwarding_secret_file: String,
    pub secret_status: ForwardingSecretStatus,
    /// Declared backend server names in `[servers]` (string-valued entries, skipping `"try"`).
    pub servers: Vec<String>,
    /// Declared backend server route-to-address mappings in `[servers]` (skipping `"try"`).
    #[serde(default)]
    pub server_addresses: BTreeMap<String, String>,
    /// Connection fallback order declared in `[servers].try`.
    pub try_order: Vec<String>,
}

/// Reads and summarizes `<root>/<working_dir>/velocity.toml` without touching unrelated fields
/// or reading `forwarding.secret` contents.
pub fn read_summary(root: &Path, working_dir: Option<&str>) -> VelocityTomlStatus {
    let canonical_root = match fs::canonicalize(root) {
        Ok(path) => path,
        Err(error) => {
            return VelocityTomlStatus::Invalid {
                reason: format!("failed to resolve node root: {error}"),
            };
        }
    };
    let effective_dir = match working_dir {
        Some(rel) if !rel.is_empty() => canonical_root.join(rel),
        _ => canonical_root.clone(),
    };
    let config_path = effective_dir.join("velocity.toml");
    let text = match fs::read_to_string(&config_path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return VelocityTomlStatus::Missing;
        }
        Err(error) => {
            return VelocityTomlStatus::Invalid {
                reason: format!("failed to read velocity.toml: {error}"),
            };
        }
    };
    let table: toml::Table = match toml::from_str(&text) {
        Ok(table) => table,
        Err(error) => {
            return VelocityTomlStatus::Invalid {
                reason: error.message().to_owned(),
            };
        }
    };

    let bind = table
        .get("bind")
        .and_then(toml::Value::as_str)
        .map(str::to_owned);
    let bind_port = bind.as_deref().and_then(parse_bind_port);
    let forwarding_mode = table
        .get("player-info-forwarding-mode")
        .and_then(toml::Value::as_str)
        .map(str::to_owned);
    let forwarding_secret_file = table
        .get("forwarding-secret-file")
        .and_then(toml::Value::as_str)
        .unwrap_or(DEFAULT_FORWARDING_SECRET_FILE)
        .to_owned();

    let resolved_cwd = fs::canonicalize(&effective_dir).unwrap_or(effective_dir);
    let secret_status =
        inspect_secret_status(&canonical_root, &resolved_cwd, &forwarding_secret_file);

    let (servers, server_addresses, try_order) = extract_servers(&table);

    VelocityTomlStatus::Loaded(VelocityTomlSummary {
        bind,
        bind_port,
        forwarding_mode,
        forwarding_secret_file,
        secret_status,
        servers,
        server_addresses,
        try_order,
    })
}

/// Reads `[servers]` route-to-address mappings from `<working_dir>/velocity.toml`, returning
/// `Ok(None)` when `velocity.toml` does not exist yet.
pub fn read_servers(working_dir: &Path) -> Result<Option<BTreeMap<String, String>>> {
    let Some(table) = read_table(working_dir)? else {
        return Ok(None);
    };
    let (_, addresses, _) = extract_servers(&table);
    Ok(Some(addresses))
}

/// Reads the deterministic `bind` port state from `<working_dir>/velocity.toml`, distinguishing
/// absent file/field ([`ConfiguredPort::Missing`]) from unparseable values ([`ConfiguredPort::Unknown`]).
pub fn read_configured_bind_port(working_dir: &Path) -> Result<ConfiguredPort> {
    let Some(table) = read_table(working_dir)? else {
        return Ok(ConfiguredPort::Missing);
    };
    let Some(bind) = table.get("bind") else {
        return Ok(ConfiguredPort::Missing);
    };
    Ok(bind
        .as_str()
        .and_then(parse_bind_port)
        .map_or(ConfiguredPort::Unknown, ConfiguredPort::Port))
}

/// Reads only the configured `bind` port from `<working_dir>/velocity.toml`, returning `None`
/// if the file is absent, invalid, or has an unparseable `bind` address.
pub fn read_bind_port(working_dir: &Path) -> Option<NonZeroU16> {
    match read_configured_bind_port(working_dir) {
        Ok(ConfiguredPort::Port(port)) => Some(port),
        _ => None,
    }
}

fn read_table(working_dir: &Path) -> Result<Option<toml::Table>> {
    let config_path = working_dir.join("velocity.toml");
    let text = match fs::read_to_string(&config_path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if fs::symlink_metadata(&config_path).is_err() {
                return Ok(None);
            }
            return Err(error)
                .with_context(|| format!("failed to read velocity.toml at {config_path:?}"));
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to read velocity.toml at {config_path:?}"));
        }
    };
    let table: toml::Table = toml::from_str(&text)
        .with_context(|| format!("invalid velocity.toml at {config_path:?}"))?;
    Ok(Some(table))
}

fn extract_servers(table: &toml::Table) -> (Vec<String>, BTreeMap<String, String>, Vec<String>) {
    let mut servers = Vec::new();
    let mut server_addresses = BTreeMap::new();
    let mut try_order = Vec::new();
    if let Some(servers_table) = table.get("servers").and_then(toml::Value::as_table) {
        for (key, value) in servers_table {
            if key == "try" {
                if let Some(items) = value.as_array() {
                    try_order.extend(
                        items
                            .iter()
                            .filter_map(toml::Value::as_str)
                            .map(str::to_owned),
                    );
                }
                continue;
            }
            if let Some(address) = value.as_str() {
                servers.push(key.clone());
                server_addresses.insert(key.clone(), address.to_owned());
            }
        }
    }
    (servers, server_addresses, try_order)
}

/// Parses a Velocity `bind` address (`0.0.0.0:25565`, `[::]:25565`, `hostname:25565`) into its port.
pub(crate) fn parse_bind_port(bind: &str) -> Option<NonZeroU16> {
    let bind = bind.trim();
    if bind.is_empty() {
        return None;
    }
    if let Ok(address) = bind.parse::<SocketAddr>() {
        return NonZeroU16::new(address.port());
    }
    if let Some(rest) = bind.strip_prefix('[') {
        let (host, tail) = rest.split_once(']')?;
        if host.is_empty() {
            return None;
        }
        let port_str = tail.strip_prefix(':')?;
        return parse_nonzero_port(port_str);
    }
    let (host, port_str) = bind.split_once(':')?;
    if host.is_empty() || port_str.contains(':') || host.chars().any(char::is_whitespace) {
        return None;
    }
    parse_nonzero_port(port_str)
}

/// Checks whether `secret_file` exists as a file strictly inside `canonical_root`, without
/// reading its contents. Detects lexical traversal, absolute escapes, and symlink escapes.
fn inspect_secret_status(
    canonical_root: &Path,
    canonical_cwd: &Path,
    secret_file: &str,
) -> ForwardingSecretStatus {
    if secret_file.is_empty() || secret_file.contains('\0') {
        return ForwardingSecretStatus::Missing;
    }
    let raw = Path::new(secret_file);
    let candidate = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        canonical_cwd.join(raw)
    };

    if let Ok(resolved) = fs::canonicalize(&candidate) {
        if !resolved.starts_with(canonical_root) {
            return ForwardingSecretStatus::OutsideWorkspace;
        }
        return match fs::metadata(&resolved) {
            Ok(meta) if meta.is_file() => ForwardingSecretStatus::Present,
            _ => ForwardingSecretStatus::Missing,
        };
    }

    // Handle broken symlinks pointing outside the workspace before checking lexical location.
    if let Ok(meta) = fs::symlink_metadata(&candidate)
        && meta.file_type().is_symlink()
        && let Ok(target) = fs::read_link(&candidate)
    {
        let resolved_target = if target.is_absolute() {
            resolve_prefix_lexically(&target)
        } else {
            let parent = candidate.parent().unwrap_or(canonical_cwd);
            resolve_prefix_lexically(&parent.join(target))
        };
        if !resolved_target.starts_with(canonical_root) {
            return ForwardingSecretStatus::OutsideWorkspace;
        }
        return ForwardingSecretStatus::Missing;
    }

    let normalized = resolve_prefix_lexically(&candidate);
    if !normalized.starts_with(canonical_root) {
        return ForwardingSecretStatus::OutsideWorkspace;
    }
    ForwardingSecretStatus::Missing
}

/// Resolves every existing prefix via `fs::canonicalize` while normalizing missing trailing
/// `.` / `..` segments lexically so non-existent escape paths are detected reliably.
fn resolve_prefix_lexically(path: &Path) -> PathBuf {
    let mut resolved = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            other => {
                resolved.push(other.as_os_str());
                if let Ok(canonical) = fs::canonicalize(&resolved) {
                    resolved = canonical;
                }
            }
        }
    }
    resolved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bind_ports_and_summarizes_velocity_toml_fault_tolerantly() {
        for (raw, expected) in [
            ("0.0.0.0:25565", Some(25565)),
            ("127.0.0.1:25577", Some(25577)),
            ("[::]:25565", Some(25565)),
            ("[::1]:25588", Some(25588)),
            ("[2001:db8::1]:25599", Some(25599)),
            ("localhost:25565", Some(25565)),
            ("proxy.example.com:25577", Some(25577)),
            ("0.0.0.0:0", None),
            ("[::]:0", None),
            ("::1", None),
            ("fe80::1", None),
            (":25565", None),
            ("localhost:70000", None),
            ("localhost:+25565", None),
            ("invalid", None),
        ] {
            assert_eq!(
                parse_bind_port(raw).map(NonZeroU16::get),
                expected,
                "{raw:?}"
            );
        }

        let root = tempfile::tempdir().unwrap();
        assert_eq!(read_summary(root.path(), None), VelocityTomlStatus::Missing);
        assert_eq!(read_bind_port(root.path()), None);
        assert_eq!(
            read_configured_bind_port(root.path()).unwrap(),
            ConfiguredPort::Missing
        );
        assert_eq!(read_servers(root.path()).unwrap(), None);

        // Invalid TOML reports Invalid without panicking.
        fs::write(root.path().join("velocity.toml"), "bind = [unterminated").unwrap();
        assert!(matches!(
            read_summary(root.path(), None),
            VelocityTomlStatus::Invalid { .. }
        ));
        assert_eq!(read_bind_port(root.path()), None);
        assert!(read_configured_bind_port(root.path()).is_err());

        // Full Velocity config with unrelated keys, IPv6 bind, [servers] + try list, and present secret.
        fs::write(root.path().join("forwarding.secret"), "super-secret").unwrap();
        fs::write(
            root.path().join("velocity.toml"),
            r#"
config-version = "2.8"
bind = "[::]:25577"
motd = "<#09add3>A Velocity Server"
show-max-players = 500
online-mode = true
player-info-forwarding-mode = "modern"
forwarding-secret-file = "forwarding.secret"
unknown-future-option = { nested = [1, 2, 3] }

[servers]
lobby = "127.0.0.1:30066"
survival = "127.0.0.1:30067"
try = ["lobby", "survival"]
non_string_ignored = 42
"#,
        )
        .unwrap();

        let VelocityTomlStatus::Loaded(summary) = read_summary(root.path(), None) else {
            panic!("expected Loaded status");
        };
        assert_eq!(summary.bind.as_deref(), Some("[::]:25577"));
        assert_eq!(summary.bind_port.map(NonZeroU16::get), Some(25577));
        assert_eq!(summary.forwarding_mode.as_deref(), Some("modern"));
        assert_eq!(summary.forwarding_secret_file, "forwarding.secret");
        assert_eq!(summary.secret_status, ForwardingSecretStatus::Present);
        assert_eq!(summary.servers, vec!["lobby", "survival"]);
        assert_eq!(
            summary.server_addresses,
            BTreeMap::from([
                ("lobby".to_owned(), "127.0.0.1:30066".to_owned()),
                ("survival".to_owned(), "127.0.0.1:30067".to_owned()),
            ])
        );
        assert_eq!(summary.try_order, vec!["lobby", "survival"]);
        assert_eq!(read_bind_port(root.path()).map(NonZeroU16::get), Some(25577));
        assert_eq!(
            read_configured_bind_port(root.path()).unwrap(),
            ConfiguredPort::Port(NonZeroU16::new(25577).unwrap())
        );
        assert_eq!(
            read_servers(root.path()).unwrap(),
            Some(summary.server_addresses)
        );

        // Escape paths (relative traversal, absolute path, symlink outside workspace) -> OutsideWorkspace.
        for secret_file in ["../outside.secret", "/etc/hosts"] {
            fs::write(
                root.path().join("velocity.toml"),
                format!("bind = \"0.0.0.0:25565\"\nforwarding-secret-file = {secret_file:?}\n"),
            )
            .unwrap();
            let VelocityTomlStatus::Loaded(escaped) = read_summary(root.path(), None) else {
                panic!("expected Loaded status");
            };
            assert_eq!(
                escaped.secret_status,
                ForwardingSecretStatus::OutsideWorkspace,
                "{secret_file:?}"
            );
        }

        // Missing file inside workspace -> Missing.
        fs::write(
            root.path().join("velocity.toml"),
            "bind = \"0.0.0.0:25565\"\nforwarding-secret-file = \"missing.secret\"\n",
        )
        .unwrap();
        let VelocityTomlStatus::Loaded(missing_secret) = read_summary(root.path(), None) else {
            panic!("expected Loaded status");
        };
        assert_eq!(missing_secret.secret_status, ForwardingSecretStatus::Missing);

        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            let outside_secret = outside.path().join("leak.secret");
            fs::write(&outside_secret, "do-not-read").unwrap();
            let link = root.path().join("linked.secret");
            std::os::unix::fs::symlink(&outside_secret, &link).unwrap();
            fs::write(
                root.path().join("velocity.toml"),
                "bind = \"0.0.0.0:25565\"\nforwarding-secret-file = \"linked.secret\"\n",
            )
            .unwrap();
            let VelocityTomlStatus::Loaded(linked) = read_summary(root.path(), None) else {
                panic!("expected Loaded status");
            };
            assert_eq!(
                linked.secret_status,
                ForwardingSecretStatus::OutsideWorkspace
            );
        }
    }
}
