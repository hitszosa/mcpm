//! Automatic one-shot migration from legacy `~/.mcpm/settings.toml` (version = 1) into the
//! modular `frontend/theme/theme.toml` (version = 2) and `frontend/link.toml` (version = 1) layout.

use std::{
    fs,
    io::{self, Write},
    path::Path,
};

use anyhow::{Context, Result};
use kacco_exec::service::{DEFAULT_LINK_IDLE_TIMEOUT, LinkConfig};
use serde::Deserialize;

use super::{frontend_dir, theme_dir};

/// Migrates legacy `~/.mcpm/settings.toml` (`version == 1`) and root theme assets if present:
/// 1. Writes `[theme]` selections to `frontend/theme/theme.toml` (`version = 2`) if absent;
/// 2. Validates and migrates any explicit `[link].idle_timeout` to `frontend/link.toml` (`version = 1`) if absent;
/// 3. Moves legacy root `styles/`, `loader_colors.toml`, and `source_colors.toml` into `frontend/theme/`;
/// 4. Deletes legacy `settings.toml` only after atomic writes succeed.
pub(super) fn migrate_v1_if_needed(root: &Path) -> Result<()> {
    let frontend = frontend_dir(root);
    let theme = theme_dir(root);
    let legacy_path = root.join("settings.toml");
    let text = match fs::read_to_string(&legacy_path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            migrate_legacy_theme_assets(root, &theme)?;
            return Ok(());
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to read legacy configuration {legacy_path:?}"));
        }
    };
    let legacy: LegacySettingsFile = toml::from_str(&text)
        .with_context(|| format!("failed to parse legacy configuration {legacy_path:?}"))?;
    if legacy
        .settings
        .as_ref()
        .is_some_and(|settings| settings.version != 1)
    {
        return Ok(());
    }

    let settings = legacy.settings.unwrap_or_default();
    let target_theme = theme.join("theme.toml");
    if !target_theme.exists() {
        let mut table = toml::map::Map::new();
        table.insert("version".into(), toml::Value::Integer(2));
        let mut section = toml::map::Map::new();
        section.insert(
            "console_dark".into(),
            toml::Value::String(
                settings
                    .console_style_dark
                    .unwrap_or_else(|| "default_dark".to_owned()),
            ),
        );
        section.insert(
            "console_light".into(),
            toml::Value::String(
                settings
                    .console_style_light
                    .unwrap_or_else(|| "default_light".to_owned()),
            ),
        );
        section.insert(
            "tui_dark".into(),
            toml::Value::String(
                settings
                    .tui_style_dark
                    .unwrap_or_else(|| "default_dark".to_owned()),
            ),
        );
        section.insert(
            "tui_light".into(),
            toml::Value::String(
                settings
                    .tui_style_light
                    .unwrap_or_else(|| "default_light".to_owned()),
            ),
        );
        table.insert("theme".into(), toml::Value::Table(section));
        let rendered = toml::to_string_pretty(&toml::Value::Table(table))
            .context("failed to serialize migrated frontend/theme/theme.toml")?;
        write_atomic(&target_theme, rendered.as_bytes())?;
    }

    if let Some(idle_timeout) = legacy.link.and_then(|link| link.idle_timeout)
        && idle_timeout != DEFAULT_LINK_IDLE_TIMEOUT.as_secs()
    {
        let target_link = frontend.join("link.toml");
        if !target_link.exists() {
            let rendered = format!("version = 1\n\n[link]\nidle_timeout = \"{idle_timeout}s\"\n");
            LinkConfig::from_toml_str(&rendered).with_context(|| {
                format!(
                    "legacy [link].idle_timeout = {idle_timeout} in {legacy_path:?} is invalid for frontend/link.toml"
                )
            })?;
            write_atomic(&target_link, rendered.as_bytes())?;
        }
    }

    migrate_legacy_theme_assets(root, &theme)?;

    fs::remove_file(&legacy_path).with_context(|| {
        format!("migrated theme configuration, but failed to delete legacy {legacy_path:?}")
    })?;
    Ok(())
}

fn migrate_legacy_theme_assets(root: &Path, theme: &Path) -> Result<()> {
    for entry in ["styles", "loader_colors.toml", "source_colors.toml"] {
        let old = root.join(entry);
        let new = theme.join(entry);
        if old.exists() && !new.exists() {
            fs::create_dir_all(theme)
                .with_context(|| format!("failed to create theme directory {theme:?}"))?;
            fs::rename(&old, &new).with_context(|| {
                format!("failed to migrate legacy theme asset {old:?} to {new:?}")
            })?;
        }
    }
    Ok(())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("target path has no parent")?;
    fs::create_dir_all(parent).with_context(|| format!("failed to create {parent:?}"))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path)
        .map_err(|error| error.error)
        .with_context(|| format!("failed to persist migrated configuration {path:?}"))?;
    Ok(())
}

#[derive(Deserialize)]
struct LegacySettingsFile {
    #[serde(default)]
    settings: Option<LegacySettings>,
    #[serde(default)]
    link: Option<LegacyLink>,
}

#[derive(Deserialize)]
struct LegacySettings {
    #[serde(default = "default_legacy_version")]
    version: u32,
    #[serde(default)]
    console_style_dark: Option<String>,
    #[serde(default)]
    console_style_light: Option<String>,
    #[serde(default)]
    tui_style_dark: Option<String>,
    #[serde(default)]
    tui_style_light: Option<String>,
}

impl Default for LegacySettings {
    fn default() -> Self {
        Self {
            version: default_legacy_version(),
            console_style_dark: None,
            console_style_light: None,
            tui_style_dark: None,
            tui_style_light: None,
        }
    }
}

fn default_legacy_version() -> u32 {
    1
}

#[derive(Deserialize)]
struct LegacyLink {
    #[serde(default)]
    idle_timeout: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::FrontendConfig;

    #[test]
    fn migrates_v1_settings_and_theme_assets_then_deletes_legacy_file() {
        let root = tempfile::tempdir().unwrap();
        fs::write(
            root.path().join("settings.toml"),
            r#"
[settings]
version = 1
console_style_dark = "default_red"
console_style_light = "default_light"
tui_style_dark = "default_magenta"
tui_style_light = "default_light"

[link]
idle_timeout = 1200
"#,
        )
        .unwrap();
        fs::create_dir_all(root.path().join("styles")).unwrap();
        fs::write(
            root.path().join("styles/ocean.toml"),
            "[[style]]\nversion = 1\nid = 'ocean'\nname = 'Ocean'\ntypes = ['console']\nprimary = 'Blue'\nsecondary = 'Cyan'\n",
        )
        .unwrap();

        migrate_v1_if_needed(root.path()).unwrap();

        assert!(!root.path().join("settings.toml").exists());
        let migrated_theme =
            fs::read_to_string(root.path().join("frontend/theme/theme.toml")).unwrap();
        assert!(migrated_theme.contains("version = 2"));
        assert!(migrated_theme.contains("console_dark = \"default_red\""));
        assert!(migrated_theme.contains("tui_dark = \"default_magenta\""));
        assert!(root.path().join("frontend/theme/styles/ocean.toml").is_file());

        let frontend = FrontendConfig::load_dir(&frontend_dir(root.path())).unwrap();
        assert_eq!(frontend.link.idle_timeout_secs(), 1200);
    }

    #[test]
    fn migrates_link_only_settings_and_orphaned_assets_and_preserves_invalid_link_timeout() {
        // 1. Link-only v1 settings.toml without [settings] section.
        let link_only = tempfile::tempdir().unwrap();
        fs::write(
            link_only.path().join("settings.toml"),
            "[link]\nidle_timeout = 900\n",
        )
        .unwrap();
        migrate_v1_if_needed(link_only.path()).unwrap();
        assert!(!link_only.path().join("settings.toml").exists());
        assert!(
            link_only
                .path()
                .join("frontend/theme/theme.toml")
                .is_file()
        );
        let loaded = FrontendConfig::load_dir(&frontend_dir(link_only.path())).unwrap();
        assert_eq!(loaded.link.idle_timeout_secs(), 900);

        // 2. Orphaned root theme assets without settings.toml.
        let orphaned = tempfile::tempdir().unwrap();
        fs::write(
            orphaned.path().join("loader_colors.toml"),
            "[loader_colors.console]\nforge = \"bright_blue\"\n",
        )
        .unwrap();
        migrate_v1_if_needed(orphaned.path()).unwrap();
        assert!(!orphaned.path().join("loader_colors.toml").exists());
        assert!(
            orphaned
                .path()
                .join("frontend/theme/loader_colors.toml")
                .is_file()
        );

        // 3. Invalid oversized idle_timeout aborts before deleting settings.toml.
        let invalid = tempfile::tempdir().unwrap();
        fs::write(
            invalid.path().join("settings.toml"),
            "[settings]\nversion = 1\n\n[link]\nidle_timeout = 99999999999\n",
        )
        .unwrap();
        assert!(migrate_v1_if_needed(invalid.path()).is_err());
        assert!(invalid.path().join("settings.toml").is_file());
        assert!(!invalid.path().join("frontend/link.toml").exists());
    }
}
