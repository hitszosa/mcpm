//! Unified lossless `velocity.toml` route synchronizer and `.mcpm/cluster-routes.json` codec.
//!
//! Handles first-boot extraction of `default-velocity.toml` from a Velocity JAR, case-insensitive
//! protection of unmanaged `[servers]` entries, `toml_edit` comment-preserving updates, `[servers].try`
//! convergence, and atomic persistence under [`WorkspaceLock`].

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    net::Ipv6Addr,
    num::NonZeroU16,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use toml_edit::{Array, DocumentMut, Item, Table, Value};
use zip::ZipArchive;

use crate::local::{
    java::command::JavaEntry,
    managed::journal::{self, WorkspaceLock},
    node::config::validate_route_key,
};

/// Current schema version for `<meta_dir>/cluster-routes.json`.
pub const CLUSTER_ROUTES_VERSION: u32 = 1;

/// Filename under `<meta_dir>/` storing managed `[servers]` route keys.
pub const CLUSTER_ROUTES_FILE: &str = "cluster-routes.json";

const DEFAULT_VELOCITY_TOML_ENTRY: &str = "default-velocity.toml";

/// Persisted v1 ledger of `[servers]` keys in `velocity.toml` owned by `[cluster]` management.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClusterRoutesLedger {
    pub version: u32,
    #[serde(default)]
    pub managed_keys: BTreeSet<String>,
}

impl Default for ClusterRoutesLedger {
    fn default() -> Self {
        Self {
            version: CLUSTER_ROUTES_VERSION,
            managed_keys: BTreeSet::new(),
        }
    }
}

/// Returns the metadata path `<root>/<meta_dir>/cluster-routes.json`.
pub fn cluster_routes_path(root: &Path) -> PathBuf {
    crate::config::layout::current().meta_path(root, CLUSTER_ROUTES_FILE)
}

/// Reads `<root>/<meta_dir>/cluster-routes.json`, returning an empty v1 ledger if absent.
pub fn read_cluster_routes(root: &Path) -> Result<ClusterRoutesLedger> {
    let path = cluster_routes_path(root);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if fs::symlink_metadata(&path).is_err() {
                return Ok(ClusterRoutesLedger::default());
            }
            return Err(error)
                .with_context(|| format!("failed to read cluster routes ledger {path:?}"));
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to read cluster routes ledger {path:?}"));
        }
    };
    let ledger: ClusterRoutesLedger = serde_json::from_slice(&bytes)
        .with_context(|| format!("invalid cluster routes ledger {path:?}"))?;
    ensure!(
        ledger.version == CLUSTER_ROUTES_VERSION,
        "unsupported cluster routes ledger version {} at {path:?}",
        ledger.version
    );
    Ok(ledger)
}

/// Atomically persists `<root>/<meta_dir>/cluster-routes.json` while holding an exclusive [`WorkspaceLock`].
pub fn write_cluster_routes_locked(
    root: &Path,
    lock: &WorkspaceLock,
    ledger: &ClusterRoutesLedger,
) -> Result<()> {
    lock.ensure_write_for(root, "writing cluster routes ledger")?;
    ensure!(
        ledger.version == CLUSTER_ROUTES_VERSION,
        "unsupported cluster routes ledger version {}",
        ledger.version
    );
    let path = cluster_routes_path(root);
    let mut bytes = serde_json::to_vec_pretty(ledger)
        .context("failed to serialize cluster routes ledger")?;
    bytes.push(b'\n');
    journal::replace(&path, &bytes)
        .with_context(|| format!("failed to persist cluster routes ledger {path:?}"))
}

/// Formats `host` and `port` for Velocity `[servers]`, automatically bracketing IPv6 literals.
pub fn format_host_port(host: &str, port: NonZeroU16) -> String {
    if host.parse::<Ipv6Addr>().is_ok() {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// Validates that `<working_dir>/velocity.toml` can be read (or extracted from `entry` when
/// absent) and returns its configured `bind` port without writing any files.
pub fn inspect_initial_velocity_toml_bind_port(
    working_dir: &Path,
    entry: &JavaEntry,
) -> Result<Option<NonZeroU16>> {
    let config_path = working_dir.join("velocity.toml");
    let doc = load_or_extract_document(&config_path, working_dir, entry)?;
    Ok(doc
        .get("bind")
        .and_then(Item::as_str)
        .and_then(super::parse_bind_port))
}

/// Acquires an exclusive [`WorkspaceLock`] on `root` and synchronizes `<working_dir>/velocity.toml`
/// and `<meta_dir>/cluster-routes.json` in one unified lossless pipeline.
pub fn sync_velocity_toml(
    root: &Path,
    working_dir: &Path,
    entry: &JavaEntry,
    declared_keys: &BTreeSet<String>,
    ready_servers: &BTreeMap<String, String>,
    configured_try: Option<&[String]>,
) -> Result<()> {
    let lock = WorkspaceLock::acquire_write(root)?;
    sync_velocity_toml_locked(
        root,
        &lock,
        working_dir,
        entry,
        declared_keys,
        ready_servers,
        configured_try,
    )
}

/// Synchronizes `<working_dir>/velocity.toml` and `<meta_dir>/cluster-routes.json` while the
/// caller holds an exclusive [`WorkspaceLock`] on `root`.
pub fn sync_velocity_toml_locked(
    root: &Path,
    lock: &WorkspaceLock,
    working_dir: &Path,
    entry: &JavaEntry,
    declared_keys: &BTreeSet<String>,
    ready_servers: &BTreeMap<String, String>,
    configured_try: Option<&[String]>,
) -> Result<()> {
    lock.ensure_write_for(root, "syncing velocity.toml")?;
    WorkspaceLock::require_clean(root)?;
    validate_sync_keys(declared_keys, ready_servers)?;

    let config_path = working_dir.join("velocity.toml");
    let mut doc = load_or_extract_document(&config_path, working_dir, entry)?;
    let ledger = read_cluster_routes(root)?;

    if let Some(servers_item) = doc.get("servers") {
        let Some(servers_table) = servers_item.as_table() else {
            bail!("velocity.toml [servers] must be a TOML table");
        };
        ensure_no_unmanaged_conflicts(servers_table, &ledger.managed_keys, declared_keys)?;
    }

    if !doc.contains_key("servers") {
        doc["servers"] = Item::Table(Table::new());
    }
    let servers_table = doc["servers"]
        .as_table_mut()
        .expect("[servers] was verified or initialized as a table");

    // Remove keys dropped from `[cluster.servers]` as well as declared keys that are not ready
    // in this pass so skipped or failed children never leave stale addresses behind.
    let stale_keys: Vec<String> = ledger
        .managed_keys
        .union(declared_keys)
        .filter(|key| !ready_servers.contains_key(*key))
        .cloned()
        .collect();
    for key in stale_keys {
        servers_table.remove(&key);
    }

    for (route, address) in ready_servers {
        upsert_string_value(servers_table, route, address);
    }

    converge_try_order(servers_table, configured_try)?;

    let union_keys: BTreeSet<String> = ledger
        .managed_keys
        .union(declared_keys)
        .cloned()
        .collect();
    if union_keys != ledger.managed_keys {
        // Record newly claimed keys before writing velocity.toml so a crash between the two
        // writes never misclassifies a freshly managed key as an unmanaged user conflict.
        let pre_ledger = ClusterRoutesLedger {
            version: CLUSTER_ROUTES_VERSION,
            managed_keys: union_keys.clone(),
        };
        write_cluster_routes_locked(root, lock, &pre_ledger)?;
    }

    let rendered = doc.to_string();
    journal::replace(&config_path, rendered.as_bytes())
        .with_context(|| format!("failed to persist velocity.toml at {config_path:?}"))?;

    if union_keys != *declared_keys || ledger.managed_keys != *declared_keys {
        let updated_ledger = ClusterRoutesLedger {
            version: CLUSTER_ROUTES_VERSION,
            managed_keys: declared_keys.clone(),
        };
        write_cluster_routes_locked(root, lock, &updated_ledger)?;
    }
    Ok(())
}

fn validate_sync_keys(
    declared_keys: &BTreeSet<String>,
    ready_servers: &BTreeMap<String, String>,
) -> Result<()> {
    let mut seen_lower: BTreeMap<String, &str> = BTreeMap::new();
    for key in declared_keys {
        validate_route_key(key)?;
        let lower = key.to_ascii_lowercase();
        if let Some(existing) = seen_lower.insert(lower, key.as_str()) {
            bail!(
                "cluster route keys {existing:?} and {key:?} differ only by ASCII case"
            );
        }
    }
    for key in ready_servers.keys() {
        ensure!(
            declared_keys.contains(key),
            "ready server route {key:?} is not present in declared cluster keys"
        );
    }
    Ok(())
}

fn load_or_extract_document(
    config_path: &Path,
    working_dir: &Path,
    entry: &JavaEntry,
) -> Result<DocumentMut> {
    match fs::read_to_string(config_path) {
        Ok(text) => text
            .parse::<DocumentMut>()
            .with_context(|| format!("failed to parse velocity.toml at {config_path:?}")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if fs::symlink_metadata(config_path).is_ok() {
                return Err(error)
                    .with_context(|| format!("failed to read velocity.toml at {config_path:?}"));
            }
            extract_default_velocity_toml(working_dir, entry)
        }
        Err(error) => {
            Err(error).with_context(|| format!("failed to read velocity.toml at {config_path:?}"))
        }
    }
}

pub(crate) fn extract_default_velocity_toml(
    working_dir: &Path,
    entry: &JavaEntry,
) -> Result<DocumentMut> {
    let JavaEntry::Jar { path } = entry else {
        bail!(
            "cannot initialize missing velocity.toml: [entry] must be type = \"jar\" to extract {DEFAULT_VELOCITY_TOML_ENTRY}"
        );
    };
    let raw_jar = Path::new(path);
    let jar_path = if raw_jar.is_absolute() {
        raw_jar.to_path_buf()
    } else {
        working_dir.join(raw_jar)
    };
    let file = File::open(&jar_path).with_context(|| {
        format!("cannot initialize missing velocity.toml: failed to open Velocity JAR {jar_path:?}")
    })?;
    let mut archive = ZipArchive::new(file).with_context(|| {
        format!("cannot initialize missing velocity.toml: invalid Velocity JAR {jar_path:?}")
    })?;
    let mut template_entry = archive.by_name(DEFAULT_VELOCITY_TOML_ENTRY).with_context(|| {
        format!(
            "cannot initialize missing velocity.toml: {DEFAULT_VELOCITY_TOML_ENTRY} not found in Velocity JAR {jar_path:?}"
        )
    })?;
    let mut text = String::new();
    template_entry
        .read_to_string(&mut text)
        .with_context(|| {
            format!(
                "cannot initialize missing velocity.toml: failed to read {DEFAULT_VELOCITY_TOML_ENTRY} from {jar_path:?}"
            )
        })?;

    let mut doc = text.parse::<DocumentMut>().with_context(|| {
        format!("invalid {DEFAULT_VELOCITY_TOML_ENTRY} extracted from Velocity JAR {jar_path:?}")
    })?;

    // Clear Velocity's bundled example servers (leaving `try` for convergence) and example forced hosts.
    if let Some(servers_table) = doc.get_mut("servers").and_then(Item::as_table_mut) {
        let example_keys: Vec<String> = servers_table
            .iter()
            .map(|(key, _)| key.to_owned())
            .filter(|key| key != "try")
            .collect();
        for key in example_keys {
            servers_table.remove(&key);
        }
    }
    if let Some(forced_hosts) = doc.get_mut("forced-hosts") {
        if let Some(table) = forced_hosts.as_table_mut() {
            table.clear();
        } else if let Some(inline) = forced_hosts.as_inline_table_mut() {
            inline.clear();
        }
    }

    Ok(doc)
}

fn ensure_no_unmanaged_conflicts(
    servers_table: &Table,
    managed_keys: &BTreeSet<String>,
    declared_keys: &BTreeSet<String>,
) -> Result<()> {
    for (existing_key, _) in servers_table.iter() {
        if existing_key == "try" || managed_keys.contains(existing_key) {
            continue;
        }
        if let Some(declared) = declared_keys
            .iter()
            .find(|declared| declared.eq_ignore_ascii_case(existing_key))
        {
            bail!(
                "velocity.toml [servers] already defines unmanaged server {existing_key:?}, which conflicts with cluster route {declared:?}"
            );
        }
    }
    Ok(())
}

fn upsert_string_value(table: &mut Table, key: &str, value: &str) {
    let mut new_value = Value::from(value);
    if let Some(existing) = table.get(key).and_then(Item::as_value) {
        *new_value.decor_mut() = existing.decor().clone();
    }
    table.insert(key, Item::Value(new_value));
}

fn converge_try_order(servers_table: &mut Table, configured_try: Option<&[String]>) -> Result<()> {
    let final_server_keys_lower: BTreeSet<String> = servers_table
        .iter()
        .filter(|(key, item)| *key != "try" && item.as_value().and_then(Value::as_str).is_some())
        .map(|(key, _)| key.to_ascii_lowercase())
        .collect();

    let candidates: Option<Vec<String>> = match configured_try {
        Some(configured) => Some(configured.to_vec()),
        None => match servers_table.get("try") {
            None => None,
            Some(item) => {
                let Some(array) = item.as_value().and_then(Value::as_array) else {
                    bail!("velocity.toml [servers].try must be an array of strings");
                };
                let mut existing = Vec::with_capacity(array.len());
                for element in array.iter() {
                    let Some(name) = element.as_str() else {
                        bail!("velocity.toml [servers].try must contain only strings");
                    };
                    existing.push(name.to_owned());
                }
                Some(existing)
            }
        },
    };

    if let Some(candidates) = candidates {
        let mut array = Array::new();
        for name in candidates {
            if final_server_keys_lower.contains(&name.to_ascii_lowercase()) {
                array.push(name);
            }
        }
        let mut new_value = Value::Array(array);
        if let Some(existing) = servers_table.get("try").and_then(Item::as_value) {
            *new_value.decor_mut() = existing.decor().clone();
        }
        servers_table.insert("try", Item::Value(new_value));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

    use super::*;
    use crate::local::node::velocity_toml::{VelocityTomlStatus, read_summary};

    const SAMPLE_DEFAULT_VELOCITY_TOML: &str = r#"# Velocity default config header
config-version = "2.7"
bind = "0.0.0.0:25565"
motd = "<#09add3>A Velocity Server"

[servers]
# Example backend servers bundled by Velocity
lobby = "127.0.0.1:30066"
factions = "127.0.0.1:30067"
minigames = "127.0.0.1:30068"
try = [
    "lobby"
]

[forced-hosts]
"lobby.example.com" = [
    "lobby"
]
"factions.example.com" = [
    "factions"
]
"#;

    fn write_velocity_jar(path: &Path, include_default_toml: bool) {
        let file = File::create(path).unwrap();
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        if include_default_toml {
            writer
                .start_file(DEFAULT_VELOCITY_TOML_ENTRY, options)
                .unwrap();
            writer
                .write_all(SAMPLE_DEFAULT_VELOCITY_TOML.as_bytes())
                .unwrap();
        } else {
            writer.start_file("META-INF/MANIFEST.MF", options).unwrap();
            writer.write_all(b"Manifest-Version: 1.0\n").unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn extracts_default_velocity_toml_from_jar_clears_examples_and_converges_try() {
        let root = tempfile::tempdir().unwrap();
        let jar_path = root.path().join("velocity.jar");
        write_velocity_jar(&jar_path, true);
        let entry = JavaEntry::Jar {
            path: "velocity.jar".into(),
        };

        // First boot: no velocity.toml exists; cluster declares `survival` (IPv6) and `event` (not ready).
        let declared = BTreeSet::from(["survival".to_owned(), "event".to_owned()]);
        let ipv6_addr = format_host_port("::1", NonZeroU16::new(30001).unwrap());
        assert_eq!(ipv6_addr, "[::1]:30001");
        assert_eq!(
            format_host_port("127.0.0.1", NonZeroU16::new(25565).unwrap()),
            "127.0.0.1:25565"
        );
        let ready = BTreeMap::from([("survival".to_owned(), ipv6_addr)]);

        sync_velocity_toml(root.path(), root.path(), &entry, &declared, &ready, None).unwrap();

        let text = fs::read_to_string(root.path().join("velocity.toml")).unwrap();
        assert!(text.contains("# Velocity default config header"));
        assert!(!text.contains("factions"));
        assert!(!text.contains("lobby.example.com"));

        let VelocityTomlStatus::Loaded(summary) = read_summary(root.path(), None) else {
            panic!("expected Loaded velocity.toml");
        };
        assert_eq!(
            summary.server_addresses,
            BTreeMap::from([("survival".to_owned(), "[::1]:30001".to_owned())])
        );
        // Bundled `try = ["lobby"]` converged to empty since `lobby` is not in final [servers].
        assert!(summary.try_order.is_empty());

        let ledger = read_cluster_routes(root.path()).unwrap();
        assert_eq!(ledger.version, CLUSTER_ROUTES_VERSION);
        assert_eq!(ledger.managed_keys, declared);
    }

    #[test]
    fn rejects_missing_velocity_toml_for_non_jar_or_jar_without_template() {
        let root = tempfile::tempdir().unwrap();
        let declared = BTreeSet::from(["lobby".to_owned()]);
        let ready = BTreeMap::from([("lobby".to_owned(), "127.0.0.1:25566".to_owned())]);

        let class_entry = JavaEntry::Class {
            main_class: "com.velocitypowered.proxy.Velocity".into(),
        };
        let err = sync_velocity_toml(root.path(), root.path(), &class_entry, &declared, &ready, None)
            .unwrap_err();
        assert!(format!("{err:#}").contains("type = \"jar\""));

        let empty_jar = root.path().join("empty.jar");
        write_velocity_jar(&empty_jar, false);
        let jar_entry = JavaEntry::Jar {
            path: "empty.jar".into(),
        };
        let err = sync_velocity_toml(root.path(), root.path(), &jar_entry, &declared, &ready, None)
            .unwrap_err();
        assert!(format!("{err:#}").contains("default-velocity.toml"));
    }

    #[test]
    fn preserves_comments_and_unmanaged_servers_blocks_case_conflicts_and_drops_stale_routes() {
        let root = tempfile::tempdir().unwrap();
        let entry = JavaEntry::Jar {
            path: "velocity.jar".into(),
        };
        fs::write(
            root.path().join("velocity.toml"),
            r#"# Keep user top comment
bind = "0.0.0.0:25577"

[servers]
# User hand-written route
Manual = "10.0.0.5:25565"
try = ["Manual", "lobby"]
"#,
        )
        .unwrap();

        // Case-insensitive conflict against unmanaged `Manual` must fail without mutating file.
        let conflict_declared = BTreeSet::from(["manual".to_owned()]);
        let conflict_ready = BTreeMap::from([("manual".to_owned(), "127.0.0.1:30000".to_owned())]);
        let err = sync_velocity_toml(
            root.path(),
            root.path(),
            &entry,
            &conflict_declared,
            &conflict_ready,
            None,
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("unmanaged server"));
        assert!(
            fs::read_to_string(root.path().join("velocity.toml"))
                .unwrap()
                .contains("Manual = \"10.0.0.5:25565\"")
        );

        // Sync two managed routes; unmanaged `Manual` and comments stay intact.
        let declared_1 = BTreeSet::from(["lobby".to_owned(), "survival".to_owned()]);
        let ready_1 = BTreeMap::from([
            ("lobby".to_owned(), "127.0.0.1:30000".to_owned()),
            ("survival".to_owned(), "127.0.0.1:30001".to_owned()),
        ]);
        let configured_try = vec!["lobby".to_owned(), "survival".to_owned(), "ghost".to_owned()];
        sync_velocity_toml(
            root.path(),
            root.path(),
            &entry,
            &declared_1,
            &ready_1,
            Some(&configured_try),
        )
        .unwrap();

        let text_1 = fs::read_to_string(root.path().join("velocity.toml")).unwrap();
        assert!(text_1.contains("# Keep user top comment"));
        assert!(text_1.contains("# User hand-written route"));
        let VelocityTomlStatus::Loaded(summary_1) = read_summary(root.path(), None) else {
            panic!("expected Loaded");
        };
        assert_eq!(
            summary_1.server_addresses,
            BTreeMap::from([
                ("Manual".to_owned(), "10.0.0.5:25565".to_owned()),
                ("lobby".to_owned(), "127.0.0.1:30000".to_owned()),
                ("survival".to_owned(), "127.0.0.1:30001".to_owned()),
            ])
        );
        assert_eq!(summary_1.try_order, vec!["lobby", "survival"]);

        // Next sync: remove `survival` from declared keys and mark `lobby` unready (skipped/failed);
        // both must be purged from [servers], `Manual` remains untouched, and `try` converges to [].
        let declared_2 = BTreeSet::from(["lobby".to_owned()]);
        let ready_2 = BTreeMap::new();
        sync_velocity_toml(root.path(), root.path(), &entry, &declared_2, &ready_2, None).unwrap();

        let VelocityTomlStatus::Loaded(summary_2) = read_summary(root.path(), None) else {
            panic!("expected Loaded");
        };
        assert_eq!(
            summary_2.server_addresses,
            BTreeMap::from([("Manual".to_owned(), "10.0.0.5:25565".to_owned())])
        );
        assert!(summary_2.try_order.is_empty());
        assert_eq!(read_cluster_routes(root.path()).unwrap().managed_keys, declared_2);
    }
}
