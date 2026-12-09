//! Stable frontend-owned JSON wire specifications for all `mcpm [node] config` subcommands.

// Imports

use crate::output::json::JsonOutput;

kacco_json::json! {
    #![derive(Debug)]
    #![json(serialize_only)]

    /// Top-level JSON object for `mcpm [node] config [CONF] [show] --json`.
    pub(crate) struct Show {
        domain: String,
        target: String,
        file: String,
        data: serde_json::Value,
        raw: Option<String>,
        secrets_redacted: [String],
    }

    /// Top-level JSON object for `mcpm [node] config [CONF] get --json`.
    pub(crate) struct Get {
        domain: String,
        target: String,
        file: String,
        entries: [Entry {
            query: String,
            key: String,
            value_type: String,
            value: serde_json::Value,
            default_used: bool,
        }],
    }

    /// Top-level JSON object for `mcpm [node] config [CONF] set` / `unset` / `patch --json`.
    pub(crate) struct Mutate {
        domain: String,
        target: String,
        file: String,
        created: bool,
        changed: bool,
        dry_run: bool,
        running: bool,
        changes: [Change {
            key: String,
            op: #[serde(rename_all = "snake_case")] enum {
                Set,
                Unset,
            },
            before: Option<serde_json::Value>,
            after: Option<serde_json::Value>,
            redacted: bool,
        }],
        warnings: [String],
    }

    /// Top-level JSON object for `mcpm [node] config [CONF] validate --json`.
    pub(crate) struct Validate {
        domain: String,
        valid: bool,
        files: [File {
            target: String,
            file: Option<String>,
            exists: Option<bool>,
            valid: bool,
            errors: [String],
        }],
    }

    /// Top-level JSON object for `mcpm [node] config [CONF] schema --json`.
    pub(crate) struct Schema {
        domain: String,
        target: String,
        file: String,
        strict: bool,
        fields: [Field {
            path: String,
            field_type: String,
            required: bool,
            required_for: Option<[String]>,
            read_only: bool,
            shortcut: Option<String>,
            shortcut_short: Option<char>,
            enum_values: Option<[String]>,
            available_for: Option<[String]>,
            description: String,
        }],
    }

    /// Top-level JSON object for `mcpm [node] config [CONF] path --json`.
    pub(crate) struct Path {
        domain: String,
        target: String,
        file: String,
        exists: bool,
    }
}

impl JsonOutput for Show {}
impl JsonOutput for Get {}
impl JsonOutput for Mutate {}
impl JsonOutput for Validate {}
impl JsonOutput for Schema {}
impl JsonOutput for Path {}
