//! Authentication configuration schema and lossless JVM property conversion shared across
//! managed Java workspaces.

use std::{collections::HashSet, path::Path};

use anyhow::{Context, Result, ensure};
use kacco_lib_macros::{ConfigFields, ConfigSchema};
use serde::{Deserialize, Serialize};

use crate::local::{java::command, managed::jvm::nonempty};

/// Explicit agent configuration; a missing or empty JAR path selects workspace-local management.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, ConfigFields, ConfigSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthlibInjector {
    /// Optional manual path to an authlib-injector JAR; omit to use the managed JAR.
    pub jar: Option<String>,
    #[serde(default)]
    /// Authentication API URL for authlib-injector.
    #[config(command = "auth", command_short = 'A')]
    pub api_url: String,
    /// Disable writing authlib-injector log files.
    pub no_log_file: Option<bool>,
    /// Control Mojang namespace compatibility mode.
    pub mojang_namespace: Option<FeatureOption>,
    /// Optional HTTP proxy URL for Mojang requests.
    pub mojang_proxy: Option<String>,
    /// Control legacy skin polyfill support.
    pub legacy_skin_polyfill: Option<FeatureOption>,
    /// authlib-injector debug flags.
    #[serde(default)]
    pub debug: Vec<String>,
    /// Java package prefixes ignored by authlib-injector class transformation.
    #[serde(default)]
    pub ignored_packages: Vec<String>,
    /// Disable authlib-injector's embedded HTTP server.
    pub disable_httpd: Option<bool>,
    /// Port for authlib-injector's embedded HTTP server.
    pub httpd_port: Option<u16>,
    /// Suppress showing server name in authlib-injector logs.
    pub no_show_server_name: Option<bool>,
    /// Control Mojang anti-feature overrides.
    pub mojang_anti_features: Option<FeatureOption>,
    /// Control player profile key handling.
    pub profile_key: Option<FeatureOption>,
    /// Control username validation behavior.
    pub username_check: Option<FeatureOption>,
}

impl AuthlibInjector {
    /// None means managed; paths are resolved by launch, not during TOML decoding.
    pub fn manual_jar(&self) -> Option<&str> {
        self.jar.as_deref().filter(|path| !path.is_empty())
    }

    pub fn validate(&self) -> Result<()> {
        nonempty(&self.api_url, "authlib-injector.apiUrl")?;
        if let Some(path) = &self.jar {
            ensure!(
                !path.contains(['\0', '=']),
                "authlib-injector.jar contains NUL or the agent option separator '='"
            );
        }
        if let Some(proxy) = &self.mojang_proxy {
            ensure!(
                !proxy.contains('\0'),
                "NUL in authlib-injector.mojangProxy"
            );
        }
        for (key, values) in [
            ("debug", &self.debug),
            ("ignoredPackages", &self.ignored_packages),
        ] {
            for value in values {
                ensure!(!value.contains('\0'), "NUL in authlib-injector.{key}");
                ensure!(
                    !value.is_empty() && !value.contains(','),
                    "authlib-injector.{key} items must be nonempty and cannot contain commas"
                );
            }
        }
        Ok(())
    }

    /// Generates one argv item per property; agent paths must already be resolved.
    pub(crate) fn arguments(&self, jar: &Path) -> Result<Vec<String>> {
        let path = jar
            .to_str()
            .context("authlib-injector JAR path is not UTF-8")?;
        ensure!(
            !path.contains('='),
            "authlib-injector JAR path contains the agent option separator '='"
        );
        let mut result = vec![format!("-javaagent:{path}={}", self.api_url)];
        for (key, value) in [
            ("noLogFile", self.no_log_file),
            ("disableHttpd", self.disable_httpd),
            ("noShowServerName", self.no_show_server_name),
        ] {
            if value == Some(true) {
                result.push(format!("-Dauthlibinjector.{key}"));
            }
        }
        for (key, value) in [
            ("mojangNamespace", self.mojang_namespace),
            ("legacySkinPolyfill", self.legacy_skin_polyfill),
            ("mojangAntiFeatures", self.mojang_anti_features),
            ("profileKey", self.profile_key),
            ("usernameCheck", self.username_check),
        ] {
            if let Some(value) = value {
                result.push(format!("-Dauthlibinjector.{key}={}", value.as_str()));
            }
        }
        if let Some(proxy) = &self.mojang_proxy {
            result.push(format!("-Dauthlibinjector.mojangProxy={proxy}"));
        }
        if let Some(port) = self.httpd_port {
            result.push(format!("-Dauthlibinjector.httpdPort={port}"));
        }
        for (key, values) in [
            ("debug", &self.debug),
            ("ignoredPackages", &self.ignored_packages),
        ] {
            if !values.is_empty() {
                result.push(format!("-Dauthlibinjector.{key}={}", values.join(",")));
            }
        }
        Ok(result)
    }

    pub(crate) fn validate_properties(&self, arguments: &[String]) -> Result<()> {
        for (name, _) in command::jvm_options(arguments) {
            if let Some(key) = name.strip_prefix("-Dauthlibinjector.") {
                ensure!(
                    !self.owns_property(key),
                    "authlib-injector.{key} is configured both as a structured field and a raw JVM property"
                );
            }
        }
        Ok(())
    }

    fn owns_property(&self, key: &str) -> bool {
        match key {
            "noLogFile" => self.no_log_file.is_some(),
            "mojangNamespace" => self.mojang_namespace.is_some(),
            "mojangProxy" => self.mojang_proxy.is_some(),
            "legacySkinPolyfill" => self.legacy_skin_polyfill.is_some(),
            "debug" => !self.debug.is_empty(),
            "ignoredPackages" => !self.ignored_packages.is_empty(),
            "disableHttpd" => self.disable_httpd.is_some(),
            "httpdPort" => self.httpd_port.is_some(),
            "noShowServerName" => self.no_show_server_name.is_some(),
            "mojangAntiFeatures" => self.mojang_anti_features.is_some(),
            "profileKey" => self.profile_key.is_some(),
            "usernameCheck" => self.username_check.is_some(),
            _ => false,
        }
    }
}

/// Feature behavior chosen by the agent, with explicit upstream default support.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ConfigSchema)]
#[serde(rename_all = "lowercase")]
pub enum FeatureOption {
    Default,
    Enabled,
    Disabled,
}

impl FeatureOption {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Enabled => "enabled",
            Self::Disabled => "disabled",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "default" => Some(Self::Default),
            "enabled" => Some(Self::Enabled),
            "disabled" => Some(Self::Disabled),
            _ => None,
        }
    }
}

impl super::overrides::Scalar for FeatureOption {
    fn parse(raw: &str, shortcut: bool) -> Result<toml::Value> {
        super::overrides::parse_named_scalar(raw, shortcut)
    }

    fn decode(value: &toml::Value) -> Result<Self> {
        super::overrides::decode_named_scalar(value)
    }
}

/// Representable `-Dauthlibinjector.<key>` value parsed from raw JVM options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PropertyValue {
    Boolean(bool),
    Integer(i64),
    String(String),
    List(Vec<String>),
}

/// Extracts representable `-Dauthlibinjector.*` properties, retaining repeated or unsupported
/// values as raw argv.
pub(crate) fn parse_properties(
    arguments: &[(usize, &str, Option<&str>)],
) -> (Vec<(String, PropertyValue)>, HashSet<usize>) {
    let mut settings = Vec::new();
    let mut consumed = HashSet::new();
    for &(index, name, value) in arguments {
        let Some(key) = name.strip_prefix("-Dauthlibinjector.") else {
            continue;
        };
        if arguments
            .iter()
            .filter(|(_, other, _)| *other == name)
            .count()
            != 1
        {
            continue;
        }
        let Some(value) = property_value(key, value) else {
            continue;
        };
        settings.push((format!("authlib-injector.{key}"), value));
        consumed.insert(index);
    }
    (settings, consumed)
}

fn property_value(key: &str, value: Option<&str>) -> Option<PropertyValue> {
    let value = value.unwrap_or("");
    Some(match key {
        "noLogFile" | "disableHttpd" | "noShowServerName" => PropertyValue::Boolean(true),
        "httpdPort" => PropertyValue::Integer(value.parse::<u16>().ok()?.into()),
        "mojangProxy" => PropertyValue::String(value.into()),
        "mojangNamespace"
        | "legacySkinPolyfill"
        | "mojangAntiFeatures"
        | "profileKey"
        | "usernameCheck" => PropertyValue::String(FeatureOption::parse(value)?.as_str().into()),
        "debug" if value.is_empty() => {
            PropertyValue::List(vec!["verbose".into(), "authlib".into()])
        }
        "debug" | "ignoredPackages" => {
            let values: Vec<String> = value.split(',').map(str::to_owned).collect();
            if values.iter().any(String::is_empty) {
                return None;
            }
            PropertyValue::List(values)
        }
        _ => return None,
    })
}
