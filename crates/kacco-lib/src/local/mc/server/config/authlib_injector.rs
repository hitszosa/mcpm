//! Minecraft server script-import adapter for the shared `authlib-injector` configuration schema.

use std::{collections::HashSet, path::Path};

use anyhow::{Result, ensure};

pub use crate::local::managed::authlib_injector::{AuthlibInjector, FeatureOption};
use crate::local::managed::authlib_injector::{self, PropertyValue};

use super::{ImportedSetting, ImportedValue};

/// Classifies agent identity using JAR metadata, and extracts only its own JVM properties.
pub(super) fn import(
    root: &Path,
    launch: &crate::local::mc::server::ServerLaunch,
) -> Result<(Vec<ImportedSetting>, HashSet<usize>)> {
    let mut index = 0;
    let mut options = Vec::new();
    let mut agent = None;
    for (name, value) in launch.command.options() {
        let raw = &launch.command.jvm[index];
        options.push((index, name, value));
        if let Some((path, api_url)) = authlib_injector::agent(raw)
            && authlib_injector::is_agent(&launch.resolve(path))
        {
            ensure!(
                agent.is_none(),
                "multiple authlib-injector agents cannot be imported as one configuration"
            );
            let path = if super::import::executable_is_absolute(path, launch.path_separator) {
                path.to_owned()
            } else {
                super::import::relative_directory(root, &launch.resolve(path))?
            };
            agent = Some((index, path, api_url));
        }
        index += if raw.contains('=') || value.is_none() {
            1
        } else {
            2
        };
    }
    let Some((index, path, api_url)) = agent else {
        return Ok((Vec::new(), HashSet::new()));
    };
    let (parsed, mut consumed) = authlib_injector::parse_properties(&options);
    let mut settings: Vec<ImportedSetting> = parsed
        .into_iter()
        .map(|(field, value)| ImportedSetting {
            field,
            value: match value {
                PropertyValue::Boolean(v) => ImportedValue::Boolean(v),
                PropertyValue::Integer(v) => ImportedValue::Integer(v),
                PropertyValue::String(v) => ImportedValue::String(v),
                PropertyValue::List(v) => ImportedValue::Arguments(v),
            },
        })
        .collect();
    consumed.insert(index);
    settings.extend([
        ImportedSetting {
            field: "authlib-injector.jar".into(),
            value: ImportedValue::String(path),
        },
        ImportedSetting {
            field: "authlib-injector.apiUrl".into(),
            value: ImportedValue::String(api_url.into()),
        },
    ]);
    Ok((settings, consumed))
}
