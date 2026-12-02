//! Load embedded defaults and user overrides; validate and atomically save theme customization.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use toml::Value;

use super::{Color, RgbColor};

mod loading;
mod palette;
use palette::Palette;
mod schemes;

const DEFAULTS: [(&str, &str); 4] = [
    ("theme.toml", include_str!("../../../config/theme.toml")),
    (
        "loader_colors.toml",
        include_str!("../../../config/loader_colors.toml"),
    ),
    (
        "styles/tui.toml",
        include_str!("../../../config/styles/tui.toml"),
    ),
    (
        "source_colors.toml",
        include_str!("../../../config/source_colors.toml"),
    ),
];

/// Effective theme values and editable source documents.
///
/// # Implementations
/// - [`Self::load`], [`Self::set`], [`Self::save_key`]: configuration loading, editing and saving.
/// - [`Self::palette_name`], [`Self::create_palette`], [`Self::save_styles`]: palette management in `schemes`.
#[derive(Clone, Debug)]
pub(crate) struct Config {
    documents: BTreeMap<String, Value>,
    theme: ThemeSelection,
    styles: BTreeMap<String, Palette>,
    loaders: ColorMap,
    sources: ColorMap,
}

impl Config {
    /// Compare effective values without treating a move to custom.toml as an edit.
    pub(crate) fn same_values(&self, other: &Self) -> bool {
        self.theme == other.theme
            && self.styles == other.styles
            && self.loaders == other.loaders
            && self.sources == other.sources
    }

    pub(crate) fn defaults() -> Self {
        Self::parse(
            DEFAULTS
                .into_iter()
                .map(|(name, text)| {
                    (
                        name.to_owned(),
                        toml::from_str(text).expect("valid embedded TOML"),
                    )
                })
                .collect(),
        )
        .expect("embedded theme must be valid")
    }

    pub(crate) fn load(directory: &Path) -> Result<Self> {
        let mut documents = Self::defaults().documents;
        for (name, document) in &mut documents {
            if name.starts_with("styles/") {
                continue;
            }
            let path = directory.join(name);
            match fs::read_to_string(&path) {
                Ok(text) => merge(
                    document,
                    toml::from_str(&text)
                        .with_context(|| format!("invalid TOML in {}", path.display()))?,
                ),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("failed to read {}", path.display()));
                }
            }
        }
        loading::styles(&mut documents, directory);
        loading::repair_selections(&mut documents);
        let config = Self::parse(documents)
            .with_context(|| format!("invalid theme configuration in {}", directory.display()))?;
        Ok(config)
    }

    fn parse(documents: BTreeMap<String, Value>) -> Result<Self> {
        #[derive(Deserialize, Debug)]
        #[serde(deny_unknown_fields)]
        struct ThemeFile {
            version: u32,
            theme: ThemeSelection,
        }
        #[derive(Deserialize, Debug)]
        #[serde(deny_unknown_fields)]
        struct LoadersFile {
            version: u32,
            loader_colors: ColorMap,
        }
        #[derive(Deserialize, Debug)]
        #[serde(deny_unknown_fields)]
        struct SourcesFile {
            version: u32,
            source_colors: ColorMap,
        }
        let file = documents["theme.toml"].clone().try_into::<ThemeFile>()?;
        ensure!(
            file.version == 2,
            "unsupported theme.toml version {}; expected 2",
            file.version
        );
        let theme = file.theme;
        let mut styles = BTreeMap::new();
        for document in documents
            .values()
            .filter(|document| document.get("style").is_some())
        {
            for value in document["style"]
                .as_array()
                .context("style must be an array")?
            {
                let palette = Palette::decode(value.clone())?;
                let id = palette.id.clone();
                ensure!(
                    styles.insert(id.clone(), palette).is_none(),
                    "duplicate style ID {id}"
                );
            }
        }
        for (id, kind) in [
            (&theme.console_dark, "console"),
            (&theme.console_light, "console"),
            (&theme.tui_dark, "tui"),
            (&theme.tui_light, "tui"),
        ] {
            let palette = styles
                .get(id)
                .with_context(|| format!("unknown {kind} style {id:?}"))?;
            ensure!(
                palette.types.iter().any(|value| value == kind),
                "style {id:?} does not support {kind}"
            );
        }
        let loaders_file = documents["loader_colors.toml"]
            .clone()
            .try_into::<LoadersFile>()?;
        ensure!(
            loaders_file.version == 1,
            "unsupported loader_colors.toml version {}; expected 1",
            loaders_file.version
        );
        let loaders = loaders_file.loader_colors;
        let sources_file = documents["source_colors.toml"]
            .clone()
            .try_into::<SourcesFile>()?;
        ensure!(
            sources_file.version == 1,
            "unsupported source_colors.toml version {}; expected 1",
            sources_file.version
        );
        let sources = sources_file.source_colors;
        Ok(Self {
            documents,
            theme,
            styles,
            loaders,
            sources,
        })
    }

    pub(crate) fn palette(&self, tui: bool) -> &Palette {
        self.palette_for(tui, crate::terminal::light_background().unwrap_or(false))
    }

    pub(crate) fn palette_for(&self, tui: bool, light: bool) -> &Palette {
        let id = match (tui, light) {
            (false, false) => &self.theme.console_dark,
            (false, true) => &self.theme.console_light,
            (true, false) => &self.theme.tui_dark,
            (true, true) => &self.theme.tui_light,
        };
        &self.styles[id]
    }

    pub(crate) fn loader_color(&self, tui: bool, id: &str) -> Option<Color> {
        if tui {
            &self.loaders.tui
        } else {
            &self.loaders.console
        }
        .get(id)
        .copied()
    }

    /// Source colors are file-configured identities, outside the palette editor.
    pub(crate) fn source_color(&self, tui: bool, id: &str) -> Option<Color> {
        if tui {
            &self.sources.tui
        } else {
            &self.sources.console
        }
        .get(id)
        .copied()
    }

    /// Stable keys shared by the CLI and interactive editor.
    pub(crate) fn entries(&self) -> Vec<(String, String)> {
        let mut entries = Vec::new();
        for key in ["console_dark", "console_light", "tui_dark", "tui_light"] {
            let value = &self.documents["theme.toml"]["theme"][key];
            entries.push((
                format!("theme.{key}"),
                value.as_str().unwrap_or("default_dark").to_owned(),
            ));
        }
        for document in self
            .documents
            .values()
            .filter(|document| document.get("style").is_some())
        {
            for style in document["style"].as_array().expect("validated styles") {
                let id = style["id"].as_str().expect("validated ID");
                for field in ["primary", "secondary"] {
                    entries.push((
                        format!("styles.{id}.{field}"),
                        style[field].as_str().expect("validated color").to_owned(),
                    ));
                }
            }
        }
        for mode in ["console", "tui"] {
            for (id, color) in self.documents["loader_colors.toml"]["loader_colors"][mode]
                .as_table()
                .expect("validated loaders")
            {
                entries.push((
                    format!("loader_colors.{mode}.{id}"),
                    color.as_str().expect("validated color").to_owned(),
                ));
            }
        }
        entries
    }

    pub(crate) fn choices(&self, key: &str) -> Vec<String> {
        if key.starts_with("theme.") {
            let kind = if key.contains("console") {
                "console"
            } else {
                "tui"
            };
            return self
                .styles
                .values()
                .filter(|style| style.types.iter().any(|value| value == kind))
                .map(|style| style.id.clone())
                .collect();
        }
        Color::TUI.into_iter().map(str::to_owned).collect()
    }

    /// Validate a draft before replacing any in-memory or on-disk state.
    pub(crate) fn set(&mut self, key: &str, value: &str) -> Result<()> {
        let mut documents = self.documents.clone();
        if let Some(field) = key.strip_prefix("theme.") {
            ensure!(
                ["console_dark", "console_light", "tui_dark", "tui_light"].contains(&field),
                "unknown theme setting {key:?}"
            );
            documents.get_mut("theme.toml").unwrap()["theme"][field] = Value::String(value.into());
        } else if let Some(rest) = key.strip_prefix("styles.") {
            let (id, field) = rest
                .rsplit_once('.')
                .context("expected styles.ID.primary or styles.ID.secondary")?;
            ensure!(
                matches!(
                    field,
                    "primary"
                        | "secondary"
                        | "important"
                        | "normal"
                        | "muted"
                        | "warning"
                        | "success"
                        | "danger"
                        | "selection_bg"
                        | "name"
                        | "types"
                ),
                "unknown style field {field:?}"
            );
            let style = documents
                .values_mut()
                .filter_map(|doc| doc.get_mut("style"))
                .filter_map(Value::as_array_mut)
                .flatten()
                .find(|style| style.get("id").and_then(Value::as_str) == Some(id))
                .with_context(|| format!("unknown style {id:?}"))?;
            if field == "types" {
                let types: Vec<_> = value.split(',').map(str::trim).collect();
                let value = Value::Array(
                    types
                        .iter()
                        .map(|kind| Value::String((*kind).into()))
                        .collect(),
                );
                style
                    .as_table_mut()
                    .context("style must be a table")?
                    .insert(field.into(), value);
                let palette = Palette::decode(style.clone())?;
                // Selections must remain compatible when a palette drops a supported type.
                for (key, fallback, kind) in default_selections() {
                    if !palette.supports(kind)
                        && documents["theme.toml"]["theme"][key].as_str() == Some(id)
                    {
                        documents.get_mut("theme.toml").unwrap()["theme"][key] =
                            Value::String(fallback);
                    }
                }
            } else {
                style
                    .as_table_mut()
                    .context("style must be a table")?
                    .insert(field.into(), Value::String(value.into()));
            }
        } else if let Some(rest) = key.strip_prefix("loader_colors.") {
            let (mode, id) = rest
                .split_once('.')
                .context("expected loader_colors.console.ID or loader_colors.tui.ID")?;
            ensure!(
                matches!(mode, "console" | "tui") && !id.is_empty() && !id.contains('.'),
                "invalid loader color key {key:?}"
            );
            documents.get_mut("loader_colors.toml").unwrap()["loader_colors"][mode]
                .as_table_mut()
                .unwrap()
                .insert(id.into(), Value::String(value.into()));
        } else {
            bail!("unknown customization key {key:?}");
        }
        *self = Self::parse(documents)?;
        Ok(())
    }

    /// Only the edited document is replaced, so unrelated user files remain intact.
    pub(crate) fn save_key(&self, directory: &Path, key: &str) -> Result<()> {
        let name = if key.starts_with("theme.") {
            "theme.toml"
        } else if key.starts_with("loader_colors.") {
            "loader_colors.toml"
        } else {
            let id = key
                .strip_prefix("styles.")
                .and_then(|rest| rest.rsplit_once('.'))
                .map(|(id, _)| id)
                .context("invalid style key")?;
            self.documents
                .iter()
                .find(|(_, document)| {
                    document
                        .get("style")
                        .and_then(Value::as_array)
                        .is_some_and(|styles| {
                            styles
                                .iter()
                                .any(|style| style.get("id").and_then(Value::as_str) == Some(id))
                        })
                })
                .map(|(name, _)| name.as_str())
                .context("palette file not found")?
        };
        self.save_document(directory, name)
    }

    pub(super) fn save_document(&self, directory: &Path, name: &str) -> Result<()> {
        let path = directory.join(name);
        let parent = path.parent().context("configuration path has no parent")?;
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(toml::to_string_pretty(&self.documents[name])?.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(&path)
            .with_context(|| format!("failed to save {}", path.display()))?;
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct ThemeSelection {
    console_dark: String,
    console_light: String,
    tui_dark: String,
    tui_light: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct ColorMap {
    console: BTreeMap<String, Color>,
    tui: BTreeMap<String, Color>,
}

/// Bundled selections define fallback IDs; no legacy identifiers are migrated here.
fn default_selections() -> [(&'static str, String, &'static str); 4] {
    let document: Value = toml::from_str(DEFAULTS[0].1).expect("valid bundled theme.toml");
    [
        ("console_dark", "console"),
        ("console_light", "console"),
        ("tui_dark", "tui"),
        ("tui_light", "tui"),
    ]
    .map(|(key, kind)| {
        (
            key,
            document["theme"][key]
                .as_str()
                .expect("bundled selection")
                .to_owned(),
            kind,
        )
    })
}

pub(crate) fn directory() -> Result<PathBuf> {
    Ok(crate::config::theme_dir(&crate::config::root_dir()?))
}

/// Tables merge recursively; style arrays merge by ID so partial overrides keep defaults.
fn merge(base: &mut Value, overlay: Value) {
    match (base, overlay) {
        (Value::Table(base), Value::Table(overlay)) => {
            for (key, value) in overlay {
                if let Some(existing) = base.get_mut(&key) {
                    merge(existing, value);
                } else {
                    base.insert(key, value);
                }
            }
        }
        (Value::Array(base), Value::Array(overlay))
            if overlay
                .iter()
                .all(|item| item.get("id").and_then(Value::as_str).is_some()) =>
        {
            for value in overlay {
                let id = value.get("id").and_then(Value::as_str);
                if let Some(existing) = base
                    .iter_mut()
                    .find(|item| id.is_some() && item.get("id").and_then(Value::as_str) == id)
                {
                    merge(existing, value);
                } else {
                    base.push(value);
                }
            }
        }
        (base, value) => *base = value,
    }
}

#[cfg(test)]
mod tests;
