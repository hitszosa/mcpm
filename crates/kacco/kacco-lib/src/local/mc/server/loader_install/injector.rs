//! Protocol codec for `mcloader-injector` v0.1.1 multi-source forwarding and structured stderr events.
//!
//! Operates strictly against the [`DownloadSource`] interface and [`DownloadOptions`] without
//! referencing any concrete source implementation (`OfficialSource`, `MappedSource`, etc.).

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

use crate::download::{DownloadOptions, DownloadSource, MappingTable, StaticForwarding};

const EVENT_PREFIX: &str = "[mcloader-injector:event] ";

/// Ordered, validated static-forwarding plan derived solely from `&[Arc<dyn DownloadSource>]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InjectorPlan {
    entries: Vec<PlannedSource>,
    skipped_sources: Vec<String>,
    options: DownloadOptions,
}

impl InjectorPlan {
    /// Collects all sources exporting [`StaticForwarding`] in configured order.
    ///
    /// Sources returning `Ok(None)` are recorded in [`Self::skipped_sources`]. Fails when
    /// no sources are configured or none support static forwarding.
    pub fn from_sources(
        sources: &[Arc<dyn DownloadSource>],
        options: DownloadOptions,
    ) -> Result<Self> {
        if sources.is_empty() {
            bail!("no download sources are configured for loader installation");
        }
        let mut entries = Vec::new();
        let mut skipped_sources = Vec::new();
        for source in sources {
            match source.static_forwarding().with_context(|| {
                format!(
                    "failed to export static forwarding rules for download source {:?}",
                    source.id()
                )
            })? {
                Some(forwarding) => entries.push(PlannedSource {
                    id: source.id().to_owned(),
                    forwarding,
                }),
                None => skipped_sources.push(source.id().to_owned()),
            }
        }
        if entries.is_empty() {
            bail!(
                "none of the configured download sources ({}) support static URL forwarding for loader installers",
                skipped_sources.join(", ")
            );
        }
        Ok(Self {
            entries,
            skipped_sources,
            options,
        })
    }

    /// Configured user-facing source IDs included in the fallback chain, in attempt order.
    pub fn source_ids(&self) -> Vec<&str> {
        self.entries.iter().map(|entry| entry.id.as_str()).collect()
    }

    /// Dynamic or unmapped source IDs skipped from installer forwarding.
    pub fn skipped_sources(&self) -> &[String] {
        &self.skipped_sources
    }

    pub fn options(&self) -> DownloadOptions {
        self.options
    }

    /// Binds this plan to a staged `mcloader-injector-agent.jar` for JVM execution.
    pub fn into_spec(self, agent_jar: PathBuf, subscribe_events: bool) -> MirrorAgentSpec {
        MirrorAgentSpec {
            agent_jar,
            plan: self,
            subscribe_events,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PlannedSource {
    id: String,
    forwarding: StaticForwarding,
}

/// Complete `mcloader-injector` v0.1.1 launch configuration for one installer execution.
#[derive(Debug, Clone)]
pub struct MirrorAgentSpec {
    pub agent_jar: PathBuf,
    pub plan: InjectorPlan,
    pub subscribe_events: bool,
}

/// Structured HTTP attempt event emitted by `mcloader-injector` v0.1.1 over stderr.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InjectorEvent {
    Download {
        source: String,
        url: String,
        target: String,
    },
    Fallback {
        from: String,
        to: String,
        url: String,
        target: String,
        reason: String,
    },
}

/// Encoded JVM agent arguments and reverse alias table for decoding structured events.
pub(super) struct EncodedAgent {
    pub(super) arguments: Vec<String>,
    pub(super) source_names: SourceNameMap,
}

/// Maps wire-safe `mcloader-injector` source aliases back to original [`DownloadSource::id`] values.
#[derive(Debug, Clone, Default)]
pub(super) struct SourceNameMap {
    alias_to_original: HashMap<String, String>,
}

impl SourceNameMap {
    fn resolve(&self, wire_id: &str) -> String {
        self.alias_to_original
            .get(wire_id)
            .cloned()
            .unwrap_or_else(|| wire_id.to_owned())
    }
}

/// Result of inspecting one trimmed output line from an instrumented installer process.
pub(super) enum ParsedLine {
    Event(InjectorEvent),
    MalformedEvent(anyhow::Error),
    Plain,
}

/// Encodes `spec` into `mcloader-injector` v0.1.1 JVM arguments (`sources` / `source.<id>`).
pub(super) fn encode(
    spec: &MirrorAgentSpec,
    agent_jar_arg: &Path,
    temp_dir_arg: &Path,
) -> Result<EncodedAgent> {
    let meta = fs::symlink_metadata(&spec.agent_jar).with_context(|| {
        format!(
            "mirror agent JAR is missing or inaccessible: {:?}",
            spec.agent_jar
        )
    })?;
    ensure!(
        meta.is_file(),
        "mirror agent JAR must be a regular file: {:?}",
        spec.agent_jar
    );
    let agent_jar = agent_jar_arg
        .to_str()
        .context("mirror agent JAR path is not valid UTF-8")?;
    ensure!(
        !agent_jar.contains('\0') && !agent_jar.contains('='),
        "mirror agent JAR path cannot contain NUL or '=': {:?}",
        spec.agent_jar
    );
    let temp_dir = temp_dir_arg
        .to_str()
        .context("mirror agent tempDir path is not valid UTF-8")?;
    ensure!(
        !temp_dir.is_empty() && !temp_dir.contains('\0'),
        "mirror agent tempDir path cannot be empty or contain NUL: {temp_dir_arg:?}"
    );

    let mut used_aliases = HashSet::new();
    let mut source_names = SourceNameMap::default();
    let mut ordered_aliases = Vec::new();
    let mut source_props = Vec::new();

    for entry in &spec.plan.entries {
        match &entry.forwarding {
            StaticForwarding::Direct => {
                let alias = allocate_alias(&entry.id, None, &mut used_aliases);
                source_names
                    .alias_to_original
                    .insert(alias.clone(), entry.id.clone());
                source_props.push(format!("-Dmcloader.injector.source.{alias}=original"));
                ordered_aliases.push(alias);
            }
            StaticForwarding::Tables(tables) => {
                ensure!(
                    !tables.is_empty(),
                    "download source {:?} exported an empty static forwarding table list",
                    entry.id
                );
                let multi_layer = tables.len() > 1;
                for (index, table) in tables.iter().enumerate() {
                    let layer = multi_layer.then_some(index + 1);
                    let alias = allocate_alias(&entry.id, layer, &mut used_aliases);
                    let encoded_table = encode_table(table)?;
                    source_names
                        .alias_to_original
                        .insert(alias.clone(), entry.id.clone());
                    source_props.push(format!("-Dmcloader.injector.source.{alias}={encoded_table}"));
                    ordered_aliases.push(alias);
                }
            }
        }
    }

    let mut arguments = Vec::with_capacity(source_props.len() + 6);
    arguments.push(format!("-javaagent:{agent_jar}"));
    arguments.push(format!(
        "-Dmcloader.injector.sources={}",
        ordered_aliases.join(",")
    ));
    arguments.extend(source_props);
    arguments.push(format!(
        "-Dmcloader.injector.connectTimeout={}",
        duration_to_java_ms(spec.plan.options.connect_timeout)
    ));
    arguments.push(format!(
        "-Dmcloader.injector.readTimeout={}",
        duration_to_java_ms(spec.plan.options.read_timeout)
    ));
    arguments.push(format!("-Dmcloader.injector.tempDir={temp_dir}"));
    if spec.subscribe_events {
        arguments.push("-Dmcloader.injector.events=stderr".to_owned());
    }

    Ok(EncodedAgent {
        arguments,
        source_names,
    })
}

/// Decodes a single trimmed installer output line if it carries the `[mcloader-injector:event] `
/// prefix (may arrive on either stderr or redirected stdout in Forge/NeoForge installers).
pub(super) fn parse_event_line(line: &str, names: &SourceNameMap) -> ParsedLine {
    let Some(payload) = line.strip_prefix(EVENT_PREFIX) else {
        return ParsedLine::Plain;
    };
    match serde_json::from_str::<WireEvent>(payload) {
        Ok(WireEvent::Download {
            source,
            url,
            target,
        }) => ParsedLine::Event(InjectorEvent::Download {
            source: names.resolve(&source),
            url,
            target,
        }),
        Ok(WireEvent::Fallback {
            from,
            to,
            url,
            target,
            reason,
        }) => ParsedLine::Event(InjectorEvent::Fallback {
            from: names.resolve(&from),
            to: names.resolve(&to),
            url,
            target,
            reason,
        }),
        Err(error) => ParsedLine::MalformedEvent(
            anyhow::Error::new(error).context("invalid mcloader-injector structured event JSON"),
        ),
    }
}

fn encode_table(table: &MappingTable) -> Result<String> {
    let mut rules = Vec::with_capacity(table.entries().len());
    for entry in table.entries() {
        let original = entry.original().as_str();
        let mirror = entry.mirror().as_str();
        ensure!(
            !original.contains(['\0', '|'])
                && !mirror.contains(['\0', '|'])
                && !original.contains("=>")
                && !mirror.contains("=>"),
            "mirror rule contains reserved separator characters: {original} => {mirror}"
        );
        rules.push(format!("{original}=>{mirror}"));
    }
    Ok(rules.join("|"))
}

fn allocate_alias(original_id: &str, layer: Option<usize>, used: &mut HashSet<String>) -> String {
    let base = sanitize_source_id(original_id);
    let candidate = match layer {
        Some(n) => format!("{base}.{n}"),
        None => base.clone(),
    };
    if used.insert(candidate.clone()) {
        return candidate;
    }
    let mut suffix = 2usize;
    loop {
        let disambiguated = format!("{candidate}_{suffix}");
        if used.insert(disambiguated.clone()) {
            return disambiguated;
        }
        suffix += 1;
    }
}

/// Converts any arbitrary `DownloadSource::id()` into a non-empty `[A-Za-z0-9._-]+` token
/// accepted by `mcloader-injector` v0.1.1's `RuleTable.validateSourceId`.
fn sanitize_source_id(id: &str) -> String {
    let sanitized: String = id
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() || sanitized.bytes().all(|b| b == b'_') {
        "source".to_owned()
    } else {
        sanitized
    }
}

fn duration_to_java_ms(duration: Duration) -> u32 {
    duration.as_millis().min(i32::MAX as u128) as u32
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WireEvent {
    Download {
        source: String,
        url: String,
        target: String,
    },
    Fallback {
        from: String,
        to: String,
        url: String,
        target: String,
        reason: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::UrlMapping;

    struct StubSource {
        id: &'static str,
        forwarding: Option<StaticForwarding>,
    }

    impl DownloadSource for StubSource {
        fn id(&self) -> &str {
            self.id
        }

        fn translate(&self, original: &url::Url) -> Result<Vec<url::Url>> {
            Ok(vec![original.clone()])
        }

        fn static_forwarding(&self) -> Result<Option<StaticForwarding>> {
            Ok(self.forwarding.clone())
        }
    }

    fn mapping(from: &str, to: &str) -> UrlMapping {
        UrlMapping::new(from.parse().unwrap(), to.parse().unwrap()).unwrap()
    }

    #[test]
    fn encodes_multi_source_layers_special_ids_and_decodes_events_back_to_original_ids() {
        let dir = tempfile::tempdir().unwrap();
        let jar = dir.path().join("injector-agent.jar");
        fs::write(&jar, b"jar").unwrap();

        let multi_table = StaticForwarding::tables(vec![
            MappingTable::new(vec![mapping(
                "https://maven.minecraftforge.net/",
                "https://m1.example/maven/",
            )])
            .unwrap(),
            MappingTable::new(vec![mapping(
                "https://maven.minecraftforge.net/",
                "https://m2.example/maven/",
            )])
            .unwrap(),
        ])
        .unwrap();

        let sources: Vec<Arc<dyn DownloadSource>> = vec![
            Arc::new(StubSource {
                id: "dynamic-only",
                forwarding: None,
            }),
            Arc::new(StubSource {
                id: "my mirror/cn",
                forwarding: Some(multi_table),
            }),
            Arc::new(StubSource {
                id: "official",
                forwarding: Some(StaticForwarding::Direct),
            }),
        ];

        let options = DownloadOptions {
            connect_timeout: Duration::from_secs(7),
            read_timeout: Duration::from_secs(19),
        };
        let plan = InjectorPlan::from_sources(&sources, options).unwrap();
        assert_eq!(plan.source_ids(), vec!["my mirror/cn", "official"]);
        assert_eq!(plan.skipped_sources(), &["dynamic-only"]);

        let spec = plan.into_spec(jar, true);
        let encoded = encode(&spec, Path::new("../injector-agent.jar"), Path::new("../tmp")).unwrap();
        assert_eq!(
            encoded.arguments,
            vec![
                "-javaagent:../injector-agent.jar",
                "-Dmcloader.injector.sources=my_mirror_cn.1,my_mirror_cn.2,official",
                "-Dmcloader.injector.source.my_mirror_cn.1=https://maven.minecraftforge.net/=>https://m1.example/maven/",
                "-Dmcloader.injector.source.my_mirror_cn.2=https://maven.minecraftforge.net/=>https://m2.example/maven/",
                "-Dmcloader.injector.source.official=original",
                "-Dmcloader.injector.connectTimeout=7000",
                "-Dmcloader.injector.readTimeout=19000",
                "-Dmcloader.injector.tempDir=../tmp",
                "-Dmcloader.injector.events=stderr",
            ]
        );

        let dl = parse_event_line(
            r#"[mcloader-injector:event] {"type":"download","source":"my_mirror_cn.1","url":"https://maven.minecraftforge.net/a.jar","target":"https://m1.example/maven/a.jar"}"#,
            &encoded.source_names,
        );
        match dl {
            ParsedLine::Event(InjectorEvent::Download {
                source,
                url,
                target,
            }) => {
                assert_eq!(source, "my mirror/cn");
                assert_eq!(url, "https://maven.minecraftforge.net/a.jar");
                assert_eq!(target, "https://m1.example/maven/a.jar");
            }
            _ => panic!("expected decoded Download event"),
        }

        let fb = parse_event_line(
            r#"[mcloader-injector:event] {"type":"fallback","from":"my_mirror_cn.2","to":"official","url":"https://maven.minecraftforge.net/a.jar","target":"https://maven.minecraftforge.net/a.jar","reason":"HTTP 404"}"#,
            &encoded.source_names,
        );
        match fb {
            ParsedLine::Event(InjectorEvent::Fallback {
                from,
                to,
                reason,
                ..
            }) => {
                assert_eq!(from, "my mirror/cn");
                assert_eq!(to, "official");
                assert_eq!(reason, "HTTP 404");
            }
            _ => panic!("expected decoded Fallback event"),
        }

        assert!(matches!(
            parse_event_line("plain java warning", &encoded.source_names),
            ParsedLine::Plain
        ));
        assert!(matches!(
            parse_event_line("[mcloader-injector:event] {broken", &encoded.source_names),
            ParsedLine::MalformedEvent(_)
        ));
    }
}
