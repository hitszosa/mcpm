//! `toml_edit` AST-backed renderer for `node.template.toml`.
//!
//! `node.template.toml` is maintained as a complete, valid, uncommented example TOML document
//! (self-validated by tests against [`super::decode_node`]). Rendering walks its AST in exact
//! source order, keeping required/selected settings active with their comments preserved and
//! commenting out every unselected optional setting and `[[restart_on]]` example in place.

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use toml_edit::{DocumentMut, InlineTable, Item, Key, Table, Value};

use super::{JavaEntry, NodeConfig, NodeOverrides, Process, decode_node};
use crate::local::managed::restart::RestartRule;

/// Complete valid uncommented example template; every schema field and comment lives here once.
pub(crate) const NODE_TEMPLATE: &str = include_str!("node.template.toml");

/// Inputs used to render a commented `node.toml` document from `node.template.toml`.
#[derive(Debug, Clone)]
pub struct NodeTemplateInput<'a> {
    pub entry: &'a JavaEntry,
    pub process: &'a Process,
    pub overrides: &'a NodeOverrides,
    pub initial_jvm_args: &'a [String],
    pub initial_proxy_args: &'a [String],
}

/// Renders the default `node.toml` for a standard JAR entry (such as `velocity.jar`), keeping all
/// optional settings and `[[restart_on]]` examples commented out.
pub fn default_template(jar_path: &str) -> Result<String> {
    let entry = JavaEntry::Jar {
        path: jar_path.to_owned(),
    };
    let process = Process::default();
    let overrides = NodeOverrides::default();
    let (rendered, _) = render_template(&NodeTemplateInput {
        entry: &entry,
        process: &process,
        overrides: &overrides,
        initial_jvm_args: &[],
        initial_proxy_args: &[],
    })?;
    Ok(rendered)
}

/// Renders a validated `node.toml` with populated `[entry]`, optional `[process]`/`[java]`/`[jvm]`/
/// `[proxy]`/`[authlib-injector]` settings and overrides, keeping all unconfigured fields commented in place.
pub fn render_template(input: &NodeTemplateInput<'_>) -> Result<(String, NodeConfig)> {
    let mut config = NodeConfig::with_entry(input.entry.clone());
    config.process = input.process.clone();
    config.jvm.extra_arguments = input.initial_jvm_args.to_vec();
    config.proxy.extra_arguments = input.initial_proxy_args.to_vec();
    input.overrides.apply(&mut config)?;
    config.validate().context("invalid node.toml")?;

    let mut active_values: BTreeMap<&str, String> = BTreeMap::new();
    active_values.insert("version", encode_setting(&config.version)?);
    if let Some(executable) = &config.java.executable {
        active_values.insert("java.executable", encode_setting(executable)?);
    }
    if let Some(dir) = &config.process.working_directory {
        active_values.insert("process.workingDirectory", encode_setting(dir)?);
    }
    if !config.process.environment.is_empty() {
        active_values.insert(
            "process.environment",
            encode_inline_env(&config.process.environment),
        );
    }
    if let Some(value) = &config.jvm.initial_heap {
        active_values.insert("jvm.initialHeap", encode_setting(value)?);
    }
    if let Some(value) = &config.jvm.maximum_heap {
        active_values.insert("jvm.maximumHeap", encode_setting(value)?);
    }
    if let Some(value) = &config.jvm.max_direct_memory {
        active_values.insert("jvm.maxDirectMemory", encode_setting(value)?);
    }
    if let Some(collector) = config.jvm.collector {
        active_values.insert("jvm.collector", encode_setting(&collector)?);
    }
    if let Some(pre_touch) = config.jvm.always_pre_touch {
        active_values.insert("jvm.alwaysPreTouch", encode_setting(&pre_touch)?);
    }
    if !config.jvm.extra_arguments.is_empty() {
        active_values.insert(
            "jvm.extraArguments",
            encode_setting(&config.jvm.extra_arguments)?,
        );
    }
    if let Some(port) = config.proxy.port {
        active_values.insert("proxy.port", encode_setting(&port)?);
    }
    if !config.proxy.extra_arguments.is_empty() {
        active_values.insert(
            "proxy.extraArguments",
            encode_setting(&config.proxy.extra_arguments)?,
        );
    }
    if let Some(auth) = &config.authlib_injector {
        active_values.insert("authlib-injector.apiUrl", encode_setting(&auth.api_url)?);
        if let Some(jar) = &auth.jar {
            active_values.insert("authlib-injector.jar", encode_setting(jar)?);
        }
        if let Some(value) = auth.no_log_file {
            active_values.insert("authlib-injector.noLogFile", encode_setting(&value)?);
        }
        if let Some(value) = auth.mojang_namespace {
            active_values.insert("authlib-injector.mojangNamespace", encode_setting(&value)?);
        }
        if let Some(value) = &auth.mojang_proxy {
            active_values.insert("authlib-injector.mojangProxy", encode_setting(value)?);
        }
        if let Some(value) = auth.legacy_skin_polyfill {
            active_values.insert(
                "authlib-injector.legacySkinPolyfill",
                encode_setting(&value)?,
            );
        }
        if !auth.debug.is_empty() {
            active_values.insert("authlib-injector.debug", encode_setting(&auth.debug)?);
        }
        if !auth.ignored_packages.is_empty() {
            active_values.insert(
                "authlib-injector.ignoredPackages",
                encode_setting(&auth.ignored_packages)?,
            );
        }
        if let Some(value) = auth.disable_httpd {
            active_values.insert("authlib-injector.disableHttpd", encode_setting(&value)?);
        }
        if let Some(value) = auth.httpd_port {
            active_values.insert("authlib-injector.httpdPort", encode_setting(&value)?);
        }
        if let Some(value) = auth.no_show_server_name {
            active_values.insert(
                "authlib-injector.noShowServerName",
                encode_setting(&value)?,
            );
        }
        if let Some(value) = auth.mojang_anti_features {
            active_values.insert(
                "authlib-injector.mojangAntiFeatures",
                encode_setting(&value)?,
            );
        }
        if let Some(value) = auth.profile_key {
            active_values.insert("authlib-injector.profileKey", encode_setting(&value)?);
        }
        if let Some(value) = auth.username_check {
            active_values.insert("authlib-injector.usernameCheck", encode_setting(&value)?);
        }
    }

    let output = render_document(
        NODE_TEMPLATE,
        &config.entry,
        &mut active_values,
        &config.restart_on.rules,
    )?;
    ensure!(
        active_values.is_empty(),
        "unsupported node template fields: {:?}",
        active_values.keys()
    );
    let verified = decode_node(&output).context("rendered node.toml failed self-validation")?;
    Ok((output, verified))
}

fn render_document(
    raw_template: &str,
    entry: &JavaEntry,
    remaining: &mut BTreeMap<&str, String>,
    restart_rules: &[RestartRule],
) -> Result<String> {
    let normalized;
    let source = if raw_template.contains('\r') {
        normalized = raw_template.replace("\r\n", "\n");
        normalized.as_str()
    } else {
        raw_template
    };
    let doc: DocumentMut = source
        .parse()
        .context("node config template is not valid TOML")?;

    let mut sections = Vec::new();
    let mut path = Vec::new();
    let mut last_position = 0isize;
    collect_sections(
        doc.as_table(),
        &mut path,
        false,
        &mut last_position,
        &mut sections,
    );
    sections.sort_by_key(|section| (!section.path.is_empty(), section.position));

    let mut output = String::with_capacity(source.len() + 256);
    if let Some(prefix) = doc.decor().prefix().and_then(|raw| raw.as_str()) {
        output.push_str(prefix);
    }

    for section in sections {
        render_section(&section, entry, remaining, &mut output)?;
    }

    if let Some(suffix) = doc.decor().suffix().and_then(|raw| raw.as_str()) {
        output.push_str(suffix);
    }
    if let Some(trailing) = doc.trailing().as_str() {
        output.push_str(trailing);
    }

    if !restart_rules.is_empty() {
        #[derive(Serialize)]
        struct RestartBlock<'a> {
            restart_on: &'a [RestartRule],
        }
        let encoded = toml::to_string_pretty(&RestartBlock {
            restart_on: restart_rules,
        })
        .context("failed to serialize restart_on rules")?;
        if !output.ends_with('\n') {
            output.push('\n');
        }
        output.push('\n');
        output.push_str(&encoded);
    }

    Ok(output)
}

struct Section<'a> {
    position: isize,
    table: &'a Table,
    path: Vec<&'a Key>,
    is_array_of_tables: bool,
}

fn collect_sections<'a>(
    table: &'a Table,
    path: &mut Vec<&'a Key>,
    is_array_of_tables: bool,
    last_position: &mut isize,
    sections: &mut Vec<Section<'a>>,
) {
    if !table.is_dotted() {
        if let Some(pos) = table.position() {
            *last_position = pos;
        }
        sections.push(Section {
            position: *last_position,
            table,
            path: path.clone(),
            is_array_of_tables,
        });
    }

    for (key, item) in table.iter() {
        let Some((key_ref, _)) = table.get_key_value(key) else {
            continue;
        };
        match item {
            Item::Table(sub) => {
                path.push(key_ref);
                collect_sections(sub, path, false, last_position, sections);
                path.pop();
            }
            Item::ArrayOfTables(array) => {
                for element in array.iter() {
                    path.push(key_ref);
                    collect_sections(element, path, true, last_position, sections);
                    path.pop();
                }
            }
            _ => {}
        }
    }
}

fn render_section(
    section: &Section<'_>,
    entry: &JavaEntry,
    remaining: &mut BTreeMap<&str, String>,
    output: &mut String,
) -> Result<()> {
    let entries = section.table.get_values();
    let visible_table = !(section.table.is_implicit() && entries.is_empty());

    let dotted_path = join_key_names(&section.path);
    let header_display = join_key_reprs(&section.path);

    if !section.path.is_empty() && (section.is_array_of_tables || visible_table) {
        if let Some(prefix) = section.table.decor().prefix().and_then(|raw| raw.as_str()) {
            output.push_str(prefix);
        }
        let suffix = section
            .table
            .decor()
            .suffix()
            .and_then(|raw| raw.as_str())
            .unwrap_or("");
        let header = if section.is_array_of_tables {
            format!("[[{header_display}]]{suffix}")
        } else {
            format!("[{header_display}]{suffix}")
        };
        let comment_header = section.is_array_of_tables
            || (dotted_path == "authlib-injector"
                && !entries.iter().any(|(key_path, _)| {
                    let full = entry_path(&dotted_path, key_path);
                    remaining.contains_key(full.as_str())
                }));
        if comment_header {
            output.push_str("# ");
        }
        output.push_str(&header);
        output.push('\n');
    }

    if !section.is_array_of_tables && dotted_path == "entry" {
        return render_entry_section(&entries, entry, output);
    }

    for (key_path, value) in entries {
        let leaf = key_path.last().expect("nonempty key path");
        if let Some(prefix) = leaf.leaf_decor().prefix().and_then(|raw| raw.as_str()) {
            output.push_str(prefix);
        }

        let key_repr = join_key_reprs(&key_path);
        let full_path = entry_path(&dotted_path, &key_path);
        let keep_template_verbatim =
            !section.is_array_of_tables
                && matches!(
                    full_path.as_str(),
                    "jvm.extraArguments" | "proxy.extraArguments"
                )
                && !remaining.contains_key(full_path.as_str());

        if keep_template_verbatim {
            let key_suffix = leaf
                .leaf_decor()
                .suffix()
                .and_then(|raw| raw.as_str())
                .unwrap_or(" ");
            output.push_str(&format!("{key_repr}{key_suffix}={value}\n"));
        } else if !section.is_array_of_tables
            && let Some(encoded) = remaining.remove(full_path.as_str())
        {
            emit_active_entry(&key_repr, &encoded, value, output);
        } else {
            let key_suffix = leaf
                .leaf_decor()
                .suffix()
                .and_then(|raw| raw.as_str())
                .unwrap_or(" ");
            let raw = format!("{key_repr}{key_suffix}={value}");
            for line in raw.lines() {
                output.push_str("# ");
                output.push_str(line);
                output.push('\n');
            }
        }
    }

    Ok(())
}

fn render_entry_section(
    template_entries: &[(Vec<&Key>, &Value)],
    entry: &JavaEntry,
    output: &mut String,
) -> Result<()> {
    match entry {
        JavaEntry::Jar { path } => {
            for (key_path, value) in template_entries {
                let leaf = key_path.last().expect("nonempty key path");
                if let Some(prefix) = leaf.leaf_decor().prefix().and_then(|raw| raw.as_str()) {
                    output.push_str(prefix);
                }
                let key_repr = join_key_reprs(key_path);
                let encoded = match leaf.get() {
                    "type" => encode_setting(&"jar")?,
                    "path" => encode_setting(path)?,
                    _ => continue,
                };
                emit_active_entry(&key_repr, &encoded, value, output);
            }
        }
        JavaEntry::Class { main_class } => {
            output.push_str(&format!("type = {}\n", encode_setting(&"class")?));
            output.push_str(&format!("mainClass = {}\n", encode_setting(main_class)?));
        }
        JavaEntry::Module { module, main_class } => {
            output.push_str(&format!("type = {}\n", encode_setting(&"module")?));
            output.push_str(&format!("module = {}\n", encode_setting(module)?));
            if let Some(main_class) = main_class {
                output.push_str(&format!("mainClass = {}\n", encode_setting(main_class)?));
            }
        }
    }
    Ok(())
}

fn emit_active_entry(key_repr: &str, encoded: &str, template_value: &Value, output: &mut String) {
    let descriptions = extract_descriptions(template_value);
    if !encoded.contains('\n') && descriptions.len() <= 1 {
        output.push_str(key_repr);
        output.push_str(" = ");
        output.push_str(encoded);
        if let Some(desc) = descriptions.first() {
            output.push_str("  ");
            output.push_str(desc);
        }
        output.push('\n');
    } else {
        output.push_str(key_repr);
        output.push_str(" = ");
        output.push_str(encoded);
        output.push('\n');
        for desc in descriptions {
            output.push_str(desc);
            output.push('\n');
        }
    }
}

fn encode_setting(value: &impl Serialize) -> Result<String> {
    #[derive(Serialize)]
    struct Wrapper<'a, T> {
        value: &'a T,
    }
    let text = toml::to_string(&Wrapper { value })?;
    Ok(text
        .strip_prefix("value = ")
        .context("unexpected TOML value encoding")?
        .trim_end()
        .to_owned())
}

fn encode_inline_env(environment: &BTreeMap<String, String>) -> String {
    let mut table = InlineTable::new();
    for (key, value) in environment {
        table.insert(key, Value::from(value.as_str()));
    }
    table.to_string()
}

fn join_key_names(path: &[&Key]) -> String {
    let mut out = String::new();
    for (index, key) in path.iter().enumerate() {
        if index > 0 {
            out.push('.');
        }
        out.push_str(key.get());
    }
    out
}

fn join_key_reprs(path: &[&Key]) -> String {
    let mut out = String::new();
    for (index, key) in path.iter().enumerate() {
        if index > 0 {
            out.push('.');
        }
        out.push_str(&key.display_repr());
    }
    out
}

fn entry_path(table_path: &str, key_path: &[&Key]) -> String {
    let key_name = join_key_names(key_path);
    if table_path.is_empty() {
        key_name
    } else {
        format!("{table_path}.{key_name}")
    }
}

fn extract_descriptions(value: &Value) -> Vec<&str> {
    let mut descriptions = Vec::new();
    if let Value::Array(array) = value
        && let Some(first) = array.iter().next()
        && let Some(prefix) = first.decor().prefix().and_then(|raw| raw.as_str())
        && let Some(first_line) = prefix.lines().next()
    {
        let trimmed = first_line.trim();
        if trimmed.starts_with('#') {
            descriptions.push(trimmed);
        }
    }
    if let Some(suffix) = value.decor().suffix().and_then(|raw| raw.as_str()) {
        let trimmed = suffix.trim();
        if trimmed.starts_with('#') {
            descriptions.push(trimmed);
        }
    }
    descriptions
}
