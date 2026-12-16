//! Focused tests for lossless TOML CST editing, key path round-tripping, 3-layer dynamic type
//! binding, and RFC 7396 JSON Merge Patch behavior.

// Imports

use anyhow::bail;
use serde_json::json;
use toml_edit::DocumentMut;

use super::{
    super::{
        config_doc::{ConfigMutation, ValueTypeHint},
        schema::{ConfigSchema, CustomFieldType, FieldType, ResolvedField, SchemaNode, bind_auto_string},
    },
    *,
};

fn validate_stub_token(val: &toml::Value) -> anyhow::Result<()> {
    match val.as_str() {
        Some("alpha" | "beta") => Ok(()),
        _ => bail!("expected alpha or beta"),
    }
}

const STUB_TOKEN_TYPE: CustomFieldType = CustomFieldType {
    name: "stub_token",
    enum_values: Some(&["alpha", "beta"]),
    bind_auto: bind_auto_string,
    validate_value: validate_stub_token,
};

/// Local schema stub keeping `toml_editor` unit tests decoupled from domain config structs.
struct StubRoot;

impl SchemaNode for StubRoot {
    fn field_type() -> FieldType {
        FieldType::Table
    }

    fn is_container() -> bool {
        true
    }

    fn lookup_path(segments: &[&str]) -> Option<ResolvedField> {
        match segments {
            [] => Some(ResolvedField {
                field_type: FieldType::Table,
                read_only: false,
            }),
            ["version"] => Some(ResolvedField {
                field_type: FieldType::U32,
                read_only: true,
            }),
            ["token"] => Some(ResolvedField {
                field_type: FieldType::Custom(&STUB_TOKEN_TYPE),
                read_only: false,
            }),
            ["env", _] => Some(ResolvedField {
                field_type: FieldType::String,
                read_only: false,
            }),
            _ => None,
        }
    }
}

#[test]
fn key_parse_roundtrip_and_assignment_operators() {
    let doc: DocumentMut = r#"
[forced-hosts]
"lobby.example.com" = ["lobby"]

[process.environment]
"JAVA.OPTS" = "-Xmx2G"
"#
    .parse()
    .unwrap();

    let shown = extract_show_document(&doc, None);
    let keys: Vec<&str> = shown.entries.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            "forced-hosts.\"lobby.example.com\"",
            "process.environment.\"JAVA.OPTS\"",
        ]
    );
    for key in keys {
        let parsed = parse_key_path(key).unwrap();
        assert_eq!(format_key_path(&parsed), key);
    }

    let online = parse_assignment("online-mode=false").unwrap();
    assert_eq!(online.key, "online-mode");
    assert_eq!(online.op, AssignOp::Set);
    assert_eq!(online.raw_value, "false");

    let remove = parse_assignment("jvm.extraArguments-=-Xmx4G").unwrap();
    assert_eq!(remove.key, "jvm.extraArguments");
    assert_eq!(remove.op, AssignOp::Remove);
    assert_eq!(remove.raw_value, "-Xmx4G");

    let quoted_dash = parse_assignment("\"foo-\"=a=b=c").unwrap();
    assert_eq!(quoted_dash.key, "\"foo-\"");
    assert_eq!(quoted_dash.op, AssignOp::Set);
    assert_eq!(quoted_dash.raw_value, "a=b=c");

    let quoted_eq = parse_assignment("process.environment.\"A=B\"=x=y").unwrap();
    assert_eq!(quoted_eq.key, "process.environment.\"A=B\"");
    assert_eq!(quoted_eq.op, AssignOp::Set);
    assert_eq!(quoted_eq.raw_value, "x=y");
}

#[test]
fn schema_driven_and_dynamic_three_layer_binding() {
    let schema = ConfigSchema::of::<StubRoot>();
    let env_field = schema.lookup_path(&["env", "PORT"]).unwrap();
    let BoundValue::Scalar(val) =
        bind_schema_value(&env_field.field_type, "25565", AssignOp::Set, ValueTypeHint::Auto)
            .unwrap()
    else {
        panic!("expected scalar");
    };
    assert_eq!(val.as_str(), Some("25565"));

    // CustomFieldType delegates both Auto and JSON/TOML validation to the descriptor.
    let token_field = schema.lookup_path(&["token"]).unwrap();
    assert!(matches!(
        bind_schema_value(&token_field.field_type, "alpha", AssignOp::Set, ValueTypeHint::Auto)
            .unwrap(),
        BoundValue::Scalar(v) if v.as_str() == Some("alpha")
    ));
    assert!(
        bind_schema_value(&token_field.field_type, "gamma", AssignOp::Set, ValueTypeHint::Auto)
            .is_err()
    );
    assert!(
        bind_schema_value(&token_field.field_type, "\"gamma\"", AssignOp::Set, ValueTypeHint::Json)
            .is_err()
    );

    // --type json rejects null.
    assert!(
        bind_schema_value(&FieldType::String, "null", AssignOp::Set, ValueTypeHint::Json).is_err()
    );

    // Read-only version rejected on set / unset.
    let mut conf_doc: DocumentMut = "version = 1\n".parse().unwrap();
    assert!(
        apply_mutations(
            &mut conf_doc,
            &[ConfigMutation::Set {
                expr: "version=2".into(),
                value_type: ValueTypeHint::Auto,
            }],
            Some(&schema),
        )
        .is_err()
    );
    assert!(
        apply_mutations(
            &mut conf_doc,
            &[ConfigMutation::Unset {
                key: "version".into(),
            }],
            Some(&schema),
        )
        .is_err()
    );

    // Dynamic 3-layer binding.
    let mut vdoc: DocumentMut = r#"
config-version = "2.8"
online-mode = true
show-max-players = 500
"#
    .parse()
    .unwrap();

    // Layer 1: existing String stays String even for numeric input.
    apply_mutations(
        &mut vdoc,
        &[ConfigMutation::Set {
            expr: "config-version=2.9".into(),
            value_type: ValueTypeHint::Auto,
        }],
        None,
    )
    .unwrap();
    assert_eq!(vdoc["config-version"].as_str(), Some("2.9"));

    // Layer 1: existing Bool/Int reject typos.
    assert!(
        apply_mutations(
            &mut vdoc,
            &[ConfigMutation::Set {
                expr: "online-mode=flase".into(),
                value_type: ValueTypeHint::Auto,
            }],
            None,
        )
        .is_err()
    );
    assert!(
        apply_mutations(
            &mut vdoc,
            &[ConfigMutation::Set {
                expr: "show-max-players=abc".into(),
                value_type: ValueTypeHint::Auto,
            }],
            None,
        )
        .is_err()
    );

    // Layer 2: new keys keep underscore versions and ISO dates as String.
    apply_mutations(
        &mut vdoc,
        &[
            ConfigMutation::Set {
                expr: "mc-tag=1_21_1".into(),
                value_type: ValueTypeHint::Auto,
            },
            ConfigMutation::Set {
                expr: "release-date=2026-01-01".into(),
                value_type: ValueTypeHint::Auto,
            },
            // Layer 3: explicit --type overrides existing type.
            ConfigMutation::Set {
                expr: "show-max-players=600".into(),
                value_type: ValueTypeHint::String,
            },
        ],
        None,
    )
    .unwrap();
    assert_eq!(vdoc["mc-tag"].as_str(), Some("1_21_1"));
    assert_eq!(vdoc["release-date"].as_str(), Some("2026-01-01"));
    assert_eq!(vdoc["show-max-players"].as_str(), Some("600"));
}

#[test]
fn hand_edited_toml_preservation_and_rfc7396_patch() {
    let mut doc: DocumentMut = r#"# Top comment
version = 1

# Inline table written by hand
inline_cfg = { b = 1 }

# Dotted keys + alignment + inline comments
[jvm]
heap.maximum   = "8G" # keep max comment
extraArguments = [
    "-XX:+UseG1GC", # keep gc comment
    "-XX:+UnlockExperimentalVMOptions",
]

# Entry header comment
[entry]
type = "jar"
path = "server.jar"

[forced-hosts]
"a.example.com" = ["lobby"]

[[restart_on]]
name = "watchdog"
type = "simple"
exit_type = "watchdog"
"#
    .parse()
    .unwrap();

    apply_mutations(
        &mut doc,
        &[
            ConfigMutation::Set {
                expr: "inline_cfg.nested.x=2".into(),
                value_type: ValueTypeHint::Auto,
            },
            ConfigMutation::Set {
                expr: "jvm.heap.maximum=12G".into(),
                value_type: ValueTypeHint::Auto,
            },
            ConfigMutation::Set {
                expr: "jvm.heap.initial=4G".into(),
                value_type: ValueTypeHint::Auto,
            },
            ConfigMutation::Set {
                expr: "jvm.extraArguments+=-XX:+UseStringDeduplication".into(),
                value_type: ValueTypeHint::Auto,
            },
            ConfigMutation::Set {
                expr: "jvm.extraArguments-=-XX:+UnlockExperimentalVMOptions".into(),
                value_type: ValueTypeHint::Auto,
            },
            ConfigMutation::Set {
                expr: "entry={ type = \"class\", mainClass = \"net.minecraft.server.Main\" }"
                    .into(),
                value_type: ValueTypeHint::Auto,
            },
            ConfigMutation::Unset {
                key: "forced-hosts.\"a.example.com\"".into(),
            },
            ConfigMutation::Set {
                expr: "restart_on+={ name = \"oom\", type = \"simple\", exit_type = \"crash\" }"
                    .into(),
                value_type: ValueTypeHint::Auto,
            },
        ],
        None,
    )
    .unwrap();

    let rendered = doc.to_string();
    assert!(
        rendered.contains("inline_cfg = { b = 1, nested = { x = 2 } }"),
        "{rendered}"
    );
    assert!(
        rendered.contains("heap.maximum   = \"12G\" # keep max comment"),
        "{rendered}"
    );
    assert!(rendered.contains("heap.initial = \"4G\""), "{rendered}");
    assert!(rendered.contains("# keep gc comment"), "{rendered}");
    assert!(rendered.contains("-XX:+UseStringDeduplication"), "{rendered}");
    assert!(!rendered.contains("UnlockExperimentalVMOptions"), "{rendered}");
    assert!(rendered.contains("# Entry header comment\n[entry]"), "{rendered}");
    assert!(!rendered.contains("path = \"server.jar\""), "{rendered}");
    assert!(
        rendered.contains("mainClass = \"net.minecraft.server.Main\""),
        "{rendered}"
    );
    assert!(rendered.contains("[forced-hosts]"), "{rendered}");
    assert!(!rendered.contains("a.example.com"), "{rendered}");

    let aot = doc["restart_on"].as_array_of_tables().unwrap();
    assert_eq!(aot.len(), 2);

    // Intermediate structural conflict on ArrayOfTables and scalar.
    assert!(
        apply_mutations(
            &mut doc,
            &[ConfigMutation::Set {
                expr: "restart_on.delay=5s".into(),
                value_type: ValueTypeHint::Auto,
            }],
            None,
        )
        .is_err()
    );

    // RFC 7396 patch: recursive merge + null deletion.
    apply_mutations(
        &mut doc,
        &[ConfigMutation::Patch {
            patch: json!({
                "inline_cfg": { "b": null, "nested": { "y": 3 } }
            }),
        }],
        None,
    )
    .unwrap();
    let after_patch = read_path_value(&doc, &["inline_cfg"]).unwrap().unwrap().1;
    assert_eq!(after_patch, json!({ "nested": { "x": 2, "y": 3 } }));

    // Setting a nested table on an empty doc emits NO spurious empty intermediate headers.
    let mut fresh: DocumentMut = String::new().parse().unwrap();
    apply_mutations(
        &mut fresh,
        &[ConfigMutation::Set {
            expr: "cluster.servers.lobby={ path = \"../lobby\", port = \"inherit\" }".into(),
            value_type: ValueTypeHint::Auto,
        }],
        None,
    )
    .unwrap();
    let fresh_text = fresh.to_string();
    assert!(fresh_text.contains("[cluster.servers.lobby]"), "{fresh_text}");
    assert!(!fresh_text.contains("[cluster]\n"), "{fresh_text}");
    assert!(!fresh_text.contains("[cluster.servers]\n"), "{fresh_text}");

    // RFC 7396 empty object patch creates an explicit empty table and records the change,
    // while a second identical empty object patch is a no-op; null-deleting a dotted leaf
    // cleans up its empty dotted wrapper.
    let empty_changes = apply_mutations(
        &mut fresh,
        &[ConfigMutation::Patch {
            patch: json!({ "forced-hosts": {} }),
        }],
        None,
    )
    .unwrap();
    assert_eq!(empty_changes.len(), 1);
    assert_eq!(empty_changes[0].key, "forced-hosts");
    assert_eq!(empty_changes[0].before, None);
    assert_eq!(empty_changes[0].after, Some(json!({})));
    assert!(fresh.to_string().contains("[forced-hosts]"));

    let noop_changes = apply_mutations(
        &mut fresh,
        &[ConfigMutation::Patch {
            patch: json!({ "forced-hosts": {} }),
        }],
        None,
    )
    .unwrap();
    assert!(noop_changes.is_empty());

    let mut dotted_doc: DocumentMut = "[jvm]\nheap.maximum = \"8G\"\n".parse().unwrap();
    apply_mutations(
        &mut dotted_doc,
        &[ConfigMutation::Patch {
            patch: json!({ "jvm": { "heap": { "maximum": null } } }),
        }],
        None,
    )
    .unwrap();
    let dotted_text = dotted_doc.to_string();
    assert!(!dotted_text.contains("heap"), "{dotted_text}");
    assert!(dotted_text.contains("[jvm]"), "{dotted_text}");
}
