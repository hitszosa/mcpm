//! Configuration schema metadata (`SchemaNode` and custom field validators) for `[[restart_on]]`
//! auto-restart rules, co-located with the authoritative [`RestartPolicy`] wire codec.

// Imports

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::local::managed::schema::{
    CustomFieldType, FieldSchema, FieldType, ResolvedField, SchemaNode, bind_auto_string,
    join_array_item_path, parse_cli_toml_value, unquote_cli_string,
};

use super::model::{
    ExitMatcher, ExitMatchers, RestartAction, RestartPolicy, RestartRuleWire, RuleKind,
    parse_duration,
};

/// Schema descriptor for human duration strings (`"500ms"`, `"5s"`, `"10m"`, `"1h30m"`),
/// delegating validation to [`crate::config::parse_duration`].
pub const DURATION_FIELD_TYPE: CustomFieldType = CustomFieldType {
    name: "duration",
    enum_values: None,
    bind_auto: bind_auto_string,
    validate_value: validate_duration_value,
};

/// Schema descriptor for [`ExitMatchers`] (all built-in exit matchers), delegating validation to
/// [`ExitMatchers`]'s Serde [`Deserialize`] implementation.
pub const EXIT_MATCHERS_FIELD_TYPE: CustomFieldType = CustomFieldType {
    name: "exit_matchers",
    enum_values: Some(ExitMatcher::ALL_NAMES),
    bind_auto: bind_exit_matchers_auto,
    validate_value: validate_exit_matchers_value,
};

impl SchemaNode for ExitMatchers {
    fn field_type() -> FieldType {
        FieldType::Custom(&EXIT_MATCHERS_FIELD_TYPE)
    }
}

/// Compile-time exhaustiveness guard ensuring [`RestartPolicy`]'s schema fields stay in sync with
/// [`RestartRuleWire`], [`RestartAction`], and [`RuleKind`].
const fn _assert_restart_rule_wire_exhaustive(wire: &RestartRuleWire) {
    let RestartRuleWire {
        name: _,
        action,
        kind,
        exit_type: _,
        exit_codes: _,
        max_runs: _,
        window: _,
        delay: _,
        initial_delay: _,
        max_delay: _,
        multiplier: _,
        reset_after: _,
        max_consecutive: _,
        condition: _,
    } = wire;
    let _ = action.as_str();
    let _ = kind.as_str();
}

impl SchemaNode for RestartPolicy {
    fn field_type() -> FieldType {
        FieldType::ArrayOfTables
    }

    fn is_container() -> bool {
        true
    }

    fn collect_fields(
        prefix: &str,
        parent_doc: &str,
        parent_read_only: bool,
        out: &mut Vec<FieldSchema>,
    ) {
        let _ = _assert_restart_rule_wire_exhaustive;

        // Top-level array-of-tables entry itself (addressable via `=`, `+=`, `unset`, and `patch`).
        out.push(FieldSchema {
            path: prefix.to_owned(),
            field_type: FieldType::ArrayOfTables,
            required: false,
            required_for: None,
            read_only: parent_read_only,
            shortcut: None,
            shortcut_short: None,
            available_for: None,
            description: parent_doc.to_owned(),
        });

        let simple = RuleKind::Simple.as_str();
        let backoff = RuleKind::Backoff.as_str();
        let custom = RuleKind::Custom.as_str();

        push_item_field(
            out,
            prefix,
            "name",
            FieldType::String,
            false,
            parent_read_only,
            None,
            "Optional unique rule identifier; defaults to 1-based position (#1, #2, ...).",
        );
        push_item_field(
            out,
            prefix,
            "action",
            FieldType::Enum(RestartAction::ALL_NAMES),
            false,
            parent_read_only,
            None,
            "Action taken when the rule matches (default: restart).",
        );
        push_item_field(
            out,
            prefix,
            "type",
            FieldType::Enum(RuleKind::ALL_NAMES),
            false,
            parent_read_only,
            None,
            "Rule evaluation mode (default: simple).",
        );
        push_item_field(
            out,
            prefix,
            "exit_type",
            FieldType::Custom(&EXIT_MATCHERS_FIELD_TYPE),
            false,
            parent_read_only,
            Some(&[simple, backoff]),
            "Exit kind matcher or list of matchers (default: crash).",
        );
        push_item_field(
            out,
            prefix,
            "exit_codes",
            FieldType::List(Box::new(FieldType::U32)),
            false,
            parent_read_only,
            Some(&[simple, backoff]),
            "Optional exit code allow-list.",
        );
        push_item_field(
            out,
            prefix,
            "max_runs",
            FieldType::U32,
            false,
            parent_read_only,
            Some(&[simple]),
            "Maximum restarts allowed within window (at least 1).",
        );
        push_item_field(
            out,
            prefix,
            "window",
            FieldType::Custom(&DURATION_FIELD_TYPE),
            false,
            parent_read_only,
            Some(&[simple]),
            "Sliding time window for max_runs; requires max_runs.",
        );
        push_item_field(
            out,
            prefix,
            "delay",
            FieldType::Custom(&DURATION_FIELD_TYPE),
            false,
            parent_read_only,
            Some(&[simple, custom]),
            "Fixed delay before restarting (defaults to Host restart default delay).",
        );
        push_item_field(
            out,
            prefix,
            "initial_delay",
            FieldType::Custom(&DURATION_FIELD_TYPE),
            false,
            parent_read_only,
            Some(&[backoff]),
            "Initial delay before exponential growth.",
        );
        push_item_field(
            out,
            prefix,
            "max_delay",
            FieldType::Custom(&DURATION_FIELD_TYPE),
            false,
            parent_read_only,
            Some(&[backoff]),
            "Maximum delay cap for exponential backoff.",
        );
        push_item_field(
            out,
            prefix,
            "multiplier",
            FieldType::F64,
            false,
            parent_read_only,
            Some(&[backoff]),
            "Exponential delay multiplier (>= 1.0).",
        );
        push_item_field(
            out,
            prefix,
            "reset_after",
            FieldType::Custom(&DURATION_FIELD_TYPE),
            false,
            parent_read_only,
            Some(&[backoff]),
            "Uptime threshold that resets the consecutive crash streak.",
        );
        push_item_field(
            out,
            prefix,
            "max_consecutive",
            FieldType::U32,
            false,
            parent_read_only,
            Some(&[backoff]),
            "Maximum consecutive backoff restarts before stopping (at least 1).",
        );
        push_item_field(
            out,
            prefix,
            "condition",
            FieldType::String,
            true,
            parent_read_only,
            Some(&[custom]),
            "CEL boolean expression evaluated on process exit.",
        );
    }

    fn lookup_path(segments: &[&str]) -> Option<ResolvedField> {
        // Array-of-tables items are not individually addressable via dotted paths; only the whole
        // `restart_on` array can be set, appended (`+=`), unset, or patched.
        segments.is_empty().then(|| ResolvedField {
            field_type: FieldType::ArrayOfTables,
            read_only: false,
        })
    }
}

/// Narrows `<policy_path>[].exit_type` in an already-collected schema field list to a domain
/// subset (such as Velocity Node excluding `watchdog` and `other_crash`) without duplicating rule
/// schema definitions.
pub fn restrict_exit_matchers(
    fields: &mut [FieldSchema],
    policy_path: &str,
    restricted: &'static CustomFieldType,
) {
    let target = join_array_item_path(policy_path, "exit_type");
    for field in fields {
        if field.path == target {
            field.field_type = FieldType::Custom(restricted);
            break;
        }
    }
}

/// Converts a raw CLI string/array literal into a candidate [`toml::Value`] for [`ExitMatchers`].
/// Authoritative validation is enforced centrally by the TOML binder via `validate_value`.
pub fn bind_exit_matchers_auto(raw: &str) -> Result<toml::Value> {
    if raw.trim_start().starts_with('[') {
        parse_cli_toml_value(raw)
    } else {
        Ok(toml::Value::String(unquote_cli_string(raw)))
    }
}

/// Validates a [`toml::Value`] as [`ExitMatchers`] via its sole Serde [`Deserialize`] codec,
/// returning the decoded matchers for optional domain-level subset checks.
pub fn decode_exit_matchers_value(value: &toml::Value) -> Result<ExitMatchers> {
    ExitMatchers::deserialize(value.clone())
        .context("expected an exit_type matcher string or array of matchers")
}

#[allow(clippy::too_many_arguments)]
fn push_item_field(
    out: &mut Vec<FieldSchema>,
    prefix: &str,
    segment: &str,
    field_type: FieldType,
    required: bool,
    read_only: bool,
    available_for: Option<&[&str]>,
    description: &str,
) {
    out.push(FieldSchema {
        path: join_array_item_path(prefix, segment),
        field_type,
        required,
        required_for: None,
        read_only,
        shortcut: None,
        shortcut_short: None,
        available_for: available_for
            .map(|variants| variants.iter().map(|v| (*v).to_owned()).collect()),
        description: description.to_owned(),
    });
}

fn validate_duration_value(value: &toml::Value) -> Result<()> {
    let Some(text) = value.as_str() else {
        bail!("expected a duration string (e.g. \"5s\", \"10m\")");
    };
    parse_duration(text).with_context(|| format!("invalid duration {text:?}"))?;
    Ok(())
}

fn validate_exit_matchers_value(value: &toml::Value) -> Result<()> {
    let _ = decode_exit_matchers_value(value)?;
    Ok(())
}
