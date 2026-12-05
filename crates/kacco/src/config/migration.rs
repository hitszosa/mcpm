//! Lossless atomic migration of Host `backend/` network configs from schema v1 to v2.
//!
//! Upgrades legacy `backend/mirrors.toml` (v1), `backend/download.toml` (v1), and retires
//! `backend/sources.toml` (v1) by merging any non-default Mod API endpoints into
//! `backend/mirrors.toml` `[official]` and any non-default HTTP timeout/user-agent into
//! `backend/download.toml` `[policy]`. Existing user comments and formatting are preserved via
//! `toml_edit`, every target document is validated through the canonical v2 parsers before any
//! write occurs, files are replaced atomically, and `sources.toml` is removed only after all
//! target writes succeed.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use kacco_lib::{
    config::{
        ensure_version, format_duration, option_positive_duration, positive_duration,
        validate_http_url,
    },
    download::{DownloadOptions, DownloadPolicyConfig, MirrorsConfig, OfficialEndpoints},
};
use serde::Deserialize;
use tempfile::NamedTempFile;
use toml_edit::{DocumentMut, Item, Table, value};

/// Migrates legacy v1 network configuration files in `dir` to v2 in place.
///
/// If `dir` or its target files do not exist, this is a no-op. If a legacy file is malformed or
/// invalid, an error is returned immediately without modifying or deleting any file on disk.
pub(super) fn migrate_backend_dir_if_needed(dir: &Path) -> Result<()> {
    let sources_path = dir.join("sources.toml");
    let mirrors_path = dir.join("mirrors.toml");
    let download_path = dir.join("download.toml");

    let sources_raw = read_optional_file(&sources_path)?;
    let mirrors_raw = read_optional_file(&mirrors_path)?;
    let download_raw = read_optional_file(&download_path)?;

    // 1. Parse and fully validate legacy sources.toml BEFORE touching anything.
    let legacy_sources = match sources_raw.as_deref() {
        Some(text) => Some(parse_legacy_sources(text).with_context(|| {
            format!("cannot migrate invalid legacy configuration {sources_path:?}")
        })?),
        None => None,
    };

    let mut staged: Vec<(PathBuf, String)> = Vec::new();

    // 2. Plan mirrors.toml upgrade / merge (preserving comments via toml_edit).
    if let Some(rendered) = plan_mirrors_migration(mirrors_raw.as_deref(), legacy_sources.as_ref())
        .with_context(|| format!("failed to plan migration for {mirrors_path:?}"))?
    {
        MirrorsConfig::from_toml_str(&rendered)
            .with_context(|| format!("migrated {mirrors_path:?} failed v2 validation"))?;
        staged.push((mirrors_path, rendered));
    }

    // 3. Plan download.toml upgrade / merge (preserving comments & exact user mirror order).
    if let Some(rendered) =
        plan_download_migration(download_raw.as_deref(), legacy_sources.as_ref())
            .with_context(|| format!("failed to plan migration for {download_path:?}"))?
    {
        DownloadPolicyConfig::from_toml_str(&rendered)
            .with_context(|| format!("migrated {download_path:?} failed v2 validation"))?;
        staged.push((download_path, rendered));
    }

    // 4. Atomically persist all staged target files before deleting legacy sources.toml.
    for (path, content) in staged {
        write_atomic(dir, &path, content.as_bytes())
            .with_context(|| format!("failed to persist migrated configuration {path:?}"))?;
    }

    // 5. Retire legacy sources.toml only after all target writes succeeded.
    if legacy_sources.is_some() {
        fs::remove_file(&sources_path).with_context(|| {
            format!("failed to remove retired legacy configuration {sources_path:?}")
        })?;
    }

    Ok(())
}

// region: Legacy sources.toml v1 schema

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LegacySourcesDocument {
    version: u32,
    http: LegacyHttpConfig,
    modrinth: LegacyModrinthConfig,
    curseforge: LegacyCurseForgeConfig,
}

impl Default for LegacySourcesDocument {
    fn default() -> Self {
        Self {
            version: 1,
            http: LegacyHttpConfig::default(),
            modrinth: LegacyModrinthConfig::default(),
            curseforge: LegacyCurseForgeConfig::default(),
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LegacyHttpConfig {
    #[serde(with = "positive_duration")]
    timeout: Duration,
    user_agent: String,
}

impl Default for LegacyHttpConfig {
    fn default() -> Self {
        Self {
            timeout: DownloadOptions::default().read_timeout,
            user_agent: String::new(),
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LegacyModrinthConfig {
    endpoint: String,
    project_url: String,
    #[serde(with = "option_positive_duration")]
    timeout: Option<Duration>,
}

impl Default for LegacyModrinthConfig {
    fn default() -> Self {
        let defaults = OfficialEndpoints::default();
        Self {
            endpoint: defaults.modrinth_api,
            project_url: defaults.modrinth_project_url,
            timeout: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LegacyCurseForgeConfig {
    endpoint: String,
    proxy_endpoint: String,
    proxy_redirect_workaround: bool,
    #[serde(with = "option_positive_duration")]
    timeout: Option<Duration>,
}

impl Default for LegacyCurseForgeConfig {
    fn default() -> Self {
        let defaults = OfficialEndpoints::default();
        Self {
            endpoint: defaults.curseforge_api,
            proxy_endpoint: defaults.curseforge_proxy_api,
            proxy_redirect_workaround: defaults.curseforge_proxy_redirect_workaround,
            timeout: None,
        }
    }
}

fn parse_legacy_sources(input: &str) -> Result<LegacySourcesDocument> {
    let doc: LegacySourcesDocument =
        toml::from_str(input).context("invalid legacy sources.toml configuration")?;
    ensure_version(doc.version, 1, "sources.toml")?;
    validate_http_url(&doc.modrinth.endpoint, "modrinth.endpoint", true)?;
    validate_http_url(&doc.modrinth.project_url, "modrinth.project_url", true)?;
    validate_http_url(&doc.curseforge.endpoint, "curseforge.endpoint", true)?;
    validate_http_url(
        &doc.curseforge.proxy_endpoint,
        "curseforge.proxy_endpoint",
        true,
    )?;
    Ok(doc)
}

// endregion

// region: Document planners

fn plan_mirrors_migration(
    existing: Option<&str>,
    legacy_sources: Option<&LegacySourcesDocument>,
) -> Result<Option<String>> {
    let defaults = OfficialEndpoints::default();
    let mut non_default_strings: Vec<(&'static str, &str)> = Vec::new();
    let mut non_default_workaround: Option<bool> = None;

    if let Some(legacy) = legacy_sources {
        if legacy.modrinth.endpoint != defaults.modrinth_api {
            non_default_strings.push(("modrinth_api", &legacy.modrinth.endpoint));
        }
        if legacy.modrinth.project_url != defaults.modrinth_project_url {
            non_default_strings.push(("modrinth_project_url", &legacy.modrinth.project_url));
        }
        if legacy.curseforge.endpoint != defaults.curseforge_api {
            non_default_strings.push(("curseforge_api", &legacy.curseforge.endpoint));
        }
        if legacy.curseforge.proxy_endpoint != defaults.curseforge_proxy_api {
            non_default_strings.push(("curseforge_proxy_api", &legacy.curseforge.proxy_endpoint));
        }
        if legacy.curseforge.proxy_redirect_workaround
            != defaults.curseforge_proxy_redirect_workaround
        {
            non_default_workaround = Some(legacy.curseforge.proxy_redirect_workaround);
        }
    }

    let has_endpoint_overrides = !non_default_strings.is_empty() || non_default_workaround.is_some();

    let (mut doc, mut dirty) = match existing {
        Some(text) => {
            let mut doc: DocumentMut = text.parse().context("invalid mirrors.toml syntax")?;
            let bumped = bump_v1_to_v2(&mut doc);
            (doc, bumped)
        }
        None if has_endpoint_overrides => {
            let mut doc = DocumentMut::new();
            doc["version"] = value(2);
            (doc, true)
        }
        None => return Ok(None),
    };

    if has_endpoint_overrides {
        let official = ensure_table(&mut doc, "official")?;
        for (key, url) in non_default_strings {
            if !official.contains_key(key) {
                official[key] = value(url);
                dirty = true;
            }
        }
        if let Some(workaround) = non_default_workaround
            && !official.contains_key("curseforge_proxy_redirect_workaround")
        {
            official["curseforge_proxy_redirect_workaround"] = value(workaround);
            dirty = true;
        }
    }

    Ok(dirty.then(|| doc.to_string()))
}

fn plan_download_migration(
    existing: Option<&str>,
    legacy_sources: Option<&LegacySourcesDocument>,
) -> Result<Option<String>> {
    let default_timeout = DownloadOptions::default().read_timeout;
    let legacy_ua = legacy_sources.and_then(|legacy| {
        let trimmed = legacy.http.user_agent.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    });
    let legacy_timeout = legacy_sources.and_then(|legacy| {
        let has_custom = legacy.http.timeout != default_timeout
            || legacy.modrinth.timeout.is_some()
            || legacy.curseforge.timeout.is_some();
        if !has_custom {
            return None;
        }
        [
            Some(legacy.http.timeout),
            legacy.modrinth.timeout,
            legacy.curseforge.timeout,
        ]
        .into_iter()
        .flatten()
        .max()
        .filter(|duration| *duration != default_timeout)
    });

    let has_http_overrides = legacy_ua.is_some() || legacy_timeout.is_some();

    let (mut doc, mut dirty) = match existing {
        Some(text) => {
            let mut doc: DocumentMut = text.parse().context("invalid download.toml syntax")?;
            let was_v1 = bump_v1_to_v2(&mut doc);
            if was_v1 && let Some(policy_item) = doc.get_mut("policy") {
                if let Some(policy) = policy_item.as_table_mut() {
                    rename_table_key_in_place(policy, "sources", "mirrors");
                } else if let Some(policy) = policy_item.as_inline_table_mut() {
                    rename_inline_table_key(policy, "sources", "mirrors");
                }
            }
            (doc, was_v1)
        }
        None if has_http_overrides => {
            let mut doc = DocumentMut::new();
            doc["version"] = value(2);
            (doc, true)
        }
        None => return Ok(None),
    };

    if has_http_overrides {
        let policy = ensure_table(&mut doc, "policy")?;
        if let Some(ua) = legacy_ua
            && !policy.contains_key("user_agent")
        {
            policy["user_agent"] = value(ua);
            dirty = true;
        }
        if let Some(timeout) = legacy_timeout
            && !policy.contains_key("read_timeout")
        {
            policy["read_timeout"] = value(format_duration(timeout));
            dirty = true;
        }
    }

    Ok(dirty.then(|| doc.to_string()))
}

// endregion

// region: TOML editing & filesystem helpers

/// Bumps top-level `version = 1` to `version = 2` while preserving surrounding formatting/comments.
fn bump_v1_to_v2(doc: &mut DocumentMut) -> bool {
    if doc.get("version").and_then(Item::as_integer) == Some(1) {
        if let Some(version_value) = doc["version"].as_value_mut() {
            let decor = version_value.decor().clone();
            let mut updated = toml_edit::Value::from(2);
            *updated.decor_mut() = decor;
            *version_value = updated;
        } else {
            doc["version"] = value(2);
        }
        return true;
    }
    false
}

/// Renames `from` to `to` in a standard TOML table while keeping its original key decor/comments
/// and value verbatim, without modifying any array elements.
fn rename_table_key_in_place(table: &mut Table, from: &str, to: &str) {
    if !table.contains_key(from) || table.contains_key(to) {
        return;
    }
    let Some((old_key, item)) = table.remove_entry(from) else {
        return;
    };
    let mut new_key = toml_edit::Key::new(to);
    *new_key.leaf_decor_mut() = old_key.leaf_decor().clone();
    table.insert_formatted(&new_key, item);
}

fn rename_inline_table_key(table: &mut toml_edit::InlineTable, from: &str, to: &str) {
    if !table.contains_key(from) || table.contains_key(to) {
        return;
    }
    let Some((old_key, val)) = table.remove_entry(from) else {
        return;
    };
    let mut new_key = toml_edit::Key::new(to);
    *new_key.leaf_decor_mut() = old_key.leaf_decor().clone();
    table.insert_formatted(&new_key, val);
}

fn ensure_table<'a>(doc: &'a mut DocumentMut, name: &str) -> Result<&'a mut Table> {
    if !doc.contains_key(name) {
        doc[name] = Item::Table(Table::new());
    } else if doc[name].is_inline_table() {
        let converted = doc[name]
            .as_inline_table()
            .expect("inline table checked")
            .clone()
            .into_table();
        doc[name] = Item::Table(converted);
    }
    match doc[name].as_table_mut() {
        Some(table) => Ok(table),
        None => bail!("expected [{name}] to be a TOML table"),
    }
}

fn read_optional_file(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("failed to read configuration {path:?}")),
    }
}

fn write_atomic(dir: &Path, destination: &Path, bytes: &[u8]) -> Result<()> {
    let mut temp = NamedTempFile::new_in(dir)
        .with_context(|| format!("failed to create temporary file in {dir:?}"))?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(destination)
        .map_err(|error| error.error)
        .with_context(|| format!("failed to atomically replace {destination:?}"))?;
    Ok(())
}

// endregion

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BackendConfig;

    #[test]
    fn migrates_custom_sources_and_v1_files_preserving_comments_and_explicit_mirror_order() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("download.toml"),
            concat!(
                "# keep download header comment\n",
                "version = 1\n\n",
                "[policy]\n",
                "# keep sources comment\n",
                "sources = [\"bmclapi\", \"official\"]\n",
                "connect_timeout = \"12s\"\n",
            ),
        )
        .unwrap();
        fs::write(
            dir.path().join("mirrors.toml"),
            concat!(
                "# keep mirrors header comment\n",
                "version = 1\n\n",
                "[official]\n",
                "modrinth_api = \"https://already-set.example/v2/\"\n",
            ),
        )
        .unwrap();
        fs::write(
            dir.path().join("sources.toml"),
            concat!(
                "version = 1\n\n",
                "[http]\n",
                "timeout = \"45s\"\n",
                "user_agent = \"custom-agent/2.0\"\n\n",
                "[modrinth]\n",
                "endpoint = \"https://custom-modrinth.example/v2/\"\n",
                "project_url = \"https://custom-modrinth.example/mod/\"\n",
                "timeout = \"60s\"\n\n",
                "[curseforge]\n",
                "endpoint = \"https://custom-cf.example/v1/\"\n",
                "proxy_endpoint = \"https://custom-proxy.example/v1/cf/\"\n",
                "proxy_redirect_workaround = false\n",
            ),
        )
        .unwrap();

        let loaded = BackendConfig::load_dir(dir.path()).unwrap();

        // Legacy sources.toml retired.
        assert!(!dir.path().join("sources.toml").exists());

        // Comments preserved and version bumped to 2.
        let download_text = fs::read_to_string(dir.path().join("download.toml")).unwrap();
        assert!(download_text.contains("# keep download header comment"));
        assert!(download_text.contains("# keep sources comment"));
        assert!(download_text.contains("version = 2"));
        assert!(download_text.contains("mirrors ="));
        assert!(!download_text.contains("sources ="));

        // Exact user mirror order preserved without injecting "mcim".
        assert_eq!(loaded.download.mirrors, vec!["bmclapi", "official"]);
        assert_eq!(loaded.download.connect_timeout, Duration::from_secs(12));
        // Max non-default timeout from sources.toml (60s > 45s) merged since read_timeout was unset.
        assert_eq!(loaded.download.read_timeout, Duration::from_secs(60));
        assert_eq!(loaded.download.user_agent, "custom-agent/2.0");

        let mirrors_text = fs::read_to_string(dir.path().join("mirrors.toml")).unwrap();
        assert!(mirrors_text.contains("# keep mirrors header comment"));
        assert!(mirrors_text.contains("version = 2"));

        // Existing mirrors.toml [official].modrinth_api NOT overwritten; others merged.
        assert_eq!(
            loaded.mirrors.official.modrinth_api,
            "https://already-set.example/v2/"
        );
        assert_eq!(
            loaded.mirrors.official.modrinth_project_url,
            "https://custom-modrinth.example/mod/"
        );
        assert_eq!(
            loaded.mirrors.official.curseforge_api,
            "https://custom-cf.example/v1/"
        );
        assert_eq!(
            loaded.mirrors.official.curseforge_proxy_api,
            "https://custom-proxy.example/v1/cf/"
        );
        assert!(!loaded.mirrors.official.curseforge_proxy_redirect_workaround);
    }

    #[test]
    fn retires_all_default_sources_toml_without_creating_empty_target_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("sources.toml"),
            concat!(
                "version = 1\n",
                "[http]\n",
                "timeout = \"30s\"\n",
                "user_agent = \"\"\n",
                "[modrinth]\n",
                "endpoint = \"https://api.modrinth.com/v2/\"\n",
                "project_url = \"https://modrinth.com/mod/\"\n",
                "[curseforge]\n",
                "endpoint = \"https://api.curseforge.com/v1/\"\n",
                "proxy_endpoint = \"https://api.curse.tools/v1/cf/\"\n",
                "proxy_redirect_workaround = true\n",
            ),
        )
        .unwrap();

        let loaded = BackendConfig::load_dir(dir.path()).unwrap();
        assert_eq!(loaded, BackendConfig::default());
        assert!(!dir.path().join("sources.toml").exists());
        assert!(!dir.path().join("mirrors.toml").exists());
        assert!(!dir.path().join("download.toml").exists());
    }

    #[test]
    fn malformed_sources_toml_fails_without_modifying_or_deleting_any_file() {
        let dir = tempfile::tempdir().unwrap();
        let bad_sources = "version = 1\n[modrinth]\nendpoint = \"ftp://not-http.example/\"\n";
        let orig_download = "version = 1\n[policy]\nsources = [\"official\"]\n";
        let orig_mirrors = "version = 1\n";
        fs::write(dir.path().join("sources.toml"), bad_sources).unwrap();
        fs::write(dir.path().join("download.toml"), orig_download).unwrap();
        fs::write(dir.path().join("mirrors.toml"), orig_mirrors).unwrap();

        let err = BackendConfig::load_dir(dir.path()).unwrap_err();
        assert!(format!("{err:#}").contains("sources.toml"));
        assert_eq!(
            fs::read_to_string(dir.path().join("sources.toml")).unwrap(),
            bad_sources
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("download.toml")).unwrap(),
            orig_download
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("mirrors.toml")).unwrap(),
            orig_mirrors
        );
    }
}
