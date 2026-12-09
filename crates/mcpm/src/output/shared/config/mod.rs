//! Shared frontend output contracts (`Console`, `TSV`, and `JSON`) for `mcpm config` and
//! `mcpm node config`.

// Imports

use kacco::operations::config::{
    ChangeOp, ConfigTarget, GetOutput, MutateOutput, PathOutput, SchemaOutput, ShowOutput,
    ValidateOutput, ValueType,
};

use crate::{
    output::{ModeSpec, StableLabel, ToJson},
    server::RemoteInfo,
};

// Modules

pub(crate) mod json;

// Private Modules

mod console;
mod tsv;

pub(crate) use console::{write_mutate_notices, write_path_notices};
pub(crate) use tsv::ShowColumn;

/// Output modes for `config [CONF] [show]` (without `--raw-file`): TTY=`Console`, non-TTY=`Tsv`.
pub(crate) const SHOW_MODE: ModeSpec = ModeSpec::table();

/// Output modes for `show --raw-file`, `get`, `set`, `unset`, `patch`, `validate`, `schema`, and
/// `path`: TTY=`Console`, non-TTY=`Console`, explicit `JSON`.
pub(crate) const CONSOLE_JSON_MODE: ModeSpec = ModeSpec::console_json();

/// Unified output model for `mcpm [node] config [CONF] [show]`.
pub(crate) struct Show<'a> {
    pub(crate) output: &'a ShowOutput,
    pub(crate) raw_file: bool,
    pub(crate) remote: Option<&'a RemoteInfo>,
}

impl ToJson for Show<'_> {
    type Spec = json::Show;

    fn to_json(&self) -> Self::Spec {
        json::Show {
            domain: self.output.domain.stable_label().to_owned(),
            target: self.output.target.stable_label().to_owned(),
            file: self.output.file.to_string_lossy().into_owned(),
            data: self.output.data.clone(),
            raw: self.output.raw.clone(),
            secrets_redacted: self.output.secrets_redacted.clone(),
        }
    }
}

/// Unified output model for `mcpm [node] config [CONF] get`.
pub(crate) struct Get<'a> {
    pub(crate) output: &'a GetOutput,
}

impl ToJson for Get<'_> {
    type Spec = json::Get;

    fn to_json(&self) -> Self::Spec {
        json::Get {
            domain: self.output.domain.stable_label().to_owned(),
            target: self.output.target.stable_label().to_owned(),
            file: self.output.file.to_string_lossy().into_owned(),
            entries: self
                .output
                .entries
                .iter()
                .map(|entry| json::get::Entry {
                    query: entry.query.clone(),
                    key: entry.key.clone(),
                    value_type: entry.value_type.stable_label().to_owned(),
                    value: entry.value.clone(),
                    default_used: entry.default_used,
                })
                .collect(),
        }
    }
}

/// Unified output model for `mcpm [node] config [CONF] set` / `unset` / `patch`.
pub(crate) struct Mutate<'a> {
    pub(crate) output: &'a MutateOutput,
}

impl ToJson for Mutate<'_> {
    type Spec = json::Mutate;

    fn to_json(&self) -> Self::Spec {
        use json::mutate::change::Op;

        json::Mutate {
            domain: self.output.domain.stable_label().to_owned(),
            target: self.output.target.stable_label().to_owned(),
            file: self.output.file.to_string_lossy().into_owned(),
            created: self.output.created,
            changed: self.output.changed,
            dry_run: self.output.dry_run,
            running: self.output.running,
            changes: self
                .output
                .changes
                .iter()
                .map(|change| json::mutate::Change {
                    key: change.key.clone(),
                    op: match change.op {
                        ChangeOp::Set => Op::Set,
                        ChangeOp::Unset => Op::Unset,
                    },
                    before: change.before.clone(),
                    after: change.after.clone(),
                    redacted: change.redacted,
                })
                .collect(),
            warnings: self.output.warnings.clone(),
        }
    }
}

/// Unified output model for `mcpm [node] config [CONF] validate`.
pub(crate) struct Validate<'a> {
    pub(crate) output: &'a ValidateOutput,
}

impl ToJson for Validate<'_> {
    type Spec = json::Validate;

    fn to_json(&self) -> Self::Spec {
        json::Validate {
            domain: self.output.domain.stable_label().to_owned(),
            valid: self.output.valid,
            files: self
                .output
                .files
                .iter()
                .map(|file| json::validate::File {
                    target: file.target.stable_label().to_owned(),
                    file: file.file.as_ref().map(|path| path.to_string_lossy().into_owned()),
                    exists: file.exists,
                    valid: file.valid,
                    errors: file.errors.clone(),
                })
                .collect(),
        }
    }
}

/// Unified output model for `mcpm [node] config [CONF] schema`.
pub(crate) struct Schema<'a> {
    pub(crate) output: &'a SchemaOutput,
}

impl ToJson for Schema<'_> {
    type Spec = json::Schema;

    fn to_json(&self) -> Self::Spec {
        json::Schema {
            domain: self.output.domain.stable_label().to_owned(),
            target: self.output.target.stable_label().to_owned(),
            file: self.output.file.to_string_lossy().into_owned(),
            strict: self.output.strict,
            fields: self
                .output
                .fields
                .iter()
                .map(|field| json::schema::Field {
                    path: field.path.clone(),
                    field_type: field.field_type.clone(),
                    required: field.required,
                    required_for: field.required_for.clone(),
                    read_only: field.read_only,
                    shortcut: field.shortcut.clone(),
                    shortcut_short: field.shortcut_short,
                    enum_values: field.enum_values.clone(),
                    available_for: field.available_for.clone(),
                    description: field.description.clone(),
                })
                .collect(),
        }
    }
}

/// Unified output model for `mcpm [node] config [CONF] path`.
pub(crate) struct Path<'a> {
    pub(crate) output: &'a PathOutput,
}

impl ToJson for Path<'_> {
    type Spec = json::Path;

    fn to_json(&self) -> Self::Spec {
        json::Path {
            domain: self.output.domain.stable_label().to_owned(),
            target: self.output.target.stable_label().to_owned(),
            file: self.output.file.to_string_lossy().into_owned(),
            exists: self.output.exists,
        }
    }
}

impl StableLabel for ConfigTarget {
    fn stable_label(&self) -> &'static str {
        self.as_str()
    }
}

impl StableLabel for ValueType {
    fn stable_label(&self) -> &'static str {
        self.as_str()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use kacco::{
        operations::config::{FlatEntry, SchemaFieldInfo, ValidatedFile},
        workspace::HostDomain,
    };
    use serde_json::json;

    use crate::output::{ConsoleMode, ToConsole, ToTsv};

    use super::*;

    #[test]
    fn tsv_escapes_control_characters_and_preserves_zero_row_header() {
        let show = ShowOutput {
            domain: HostDomain::Server,
            target: ConfigTarget::Server,
            file: PathBuf::from("/srv/server.properties"),
            filename: "server.properties".into(),
            data: json!({ "motd": "a\tb\nc" }),
            sections: Vec::new(),
            entries: vec![FlatEntry {
                key: "motd".into(),
                value_type: ValueType::String,
                value: json!("a\tb\nc"),
                tsv_value: "a\tb\nc".into(),
                redacted: false,
            }],
            raw: None,
            secrets_redacted: Vec::new(),
        };
        let mut tsv = Vec::new();
        Show {
            output: &show,
            raw_file: false,
            remote: None,
        }
        .to_tsv(&mut tsv, ShowColumn::DEFAULTS, true)
        .unwrap();
        assert_eq!(
            String::from_utf8(tsv).unwrap(),
            "key\tvalue_type\tvalue\tredacted\nmotd\tstring\ta\\tb\\nc\tfalse\n"
        );

        let empty_show = ShowOutput {
            entries: Vec::new(),
            ..show
        };
        let mut empty_tsv = Vec::new();
        Show {
            output: &empty_show,
            raw_file: false,
            remote: None,
        }
        .to_tsv(&mut empty_tsv, ShowColumn::DEFAULTS, true)
        .unwrap();
        assert_eq!(
            String::from_utf8(empty_tsv).unwrap(),
            "key\tvalue_type\tvalue\tredacted\n"
        );
    }

    #[test]
    fn console_plain_validate_schema_and_path_stdout_stderr_split() {
        let validate = ValidateOutput {
            domain: HostDomain::Server,
            valid: false,
            files: vec![
                ValidatedFile {
                    target: ConfigTarget::Conf,
                    filename: "conf.toml".into(),
                    file: Some(PathBuf::from("/srv/conf.toml")),
                    exists: Some(true),
                    valid: true,
                    errors: Vec::new(),
                },
                ValidatedFile {
                    target: ConfigTarget::Launch,
                    filename: "launch.toml".into(),
                    file: Some(PathBuf::from("/srv/launch.toml")),
                    exists: Some(true),
                    valid: false,
                    errors: vec!["bad entry".into()],
                },
                ValidatedFile {
                    target: ConfigTarget::Server,
                    filename: "server.properties".into(),
                    file: None,
                    exists: None,
                    valid: false,
                    errors: vec!["invalid launch.toml".into()],
                },
            ],
        };
        let mut out = Vec::new();
        Validate { output: &validate }
            .to_console(&mut out, ConsoleMode::Plain)
            .unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "[OK] conf.toml  /srv/conf.toml\n\
             [INVALID] launch.toml  /srv/launch.toml\n\
             \x20\x20- bad entry\n\
             [INVALID] server.properties\n\
             \x20\x20- invalid launch.toml\n"
        );

        let schema = SchemaOutput {
            domain: HostDomain::Server,
            target: ConfigTarget::Conf,
            file: PathBuf::from("/srv/conf.toml"),
            filename: "conf.toml".into(),
            strict: true,
            fields: vec![
                SchemaFieldInfo {
                    path: "entry.mainClass".into(),
                    field_type: "string".into(),
                    required: false,
                    required_for: Some(vec!["class".into()]),
                    read_only: false,
                    shortcut: None,
                    shortcut_short: None,
                    enum_values: None,
                    available_for: Some(vec!["class".into(), "module".into()]),
                    description: "Main class name.".into(),
                },
                SchemaFieldInfo {
                    path: "restart_on[].exit_type".into(),
                    field_type: "exit_matchers".into(),
                    required: false,
                    required_for: None,
                    read_only: false,
                    shortcut: None,
                    shortcut_short: None,
                    enum_values: Some(vec!["crash".into(), "exit".into()]),
                    available_for: Some(vec!["simple".into(), "backoff".into()]),
                    description: "Exit matchers.".into(),
                },
            ],
        };
        let mut schema_out = Vec::new();
        Schema { output: &schema }
            .to_console(&mut schema_out, ConsoleMode::Plain)
            .unwrap();
        assert_eq!(
            String::from_utf8(schema_out).unwrap(),
            "Schema for conf.toml (strict)\n\
             \x20\x20entry.mainClass  string  [required: class]  [Available class|module]\n\
             \x20\x20\x20\x20Main class name.\n\
             \x20\x20restart_on[].exit_type  exit_matchers(crash|exit)  [optional]  [Available simple|backoff]\n\
             \x20\x20\x20\x20Exit matchers.\n"
        );

        let missing_path = PathOutput {
            domain: HostDomain::Server,
            target: ConfigTarget::Server,
            file: PathBuf::from("/srv/server.properties"),
            exists: false,
        };
        let mut stdout = Vec::new();
        Path {
            output: &missing_path,
        }
        .to_console(&mut stdout, ConsoleMode::Interactive)
        .unwrap();
        assert_eq!(
            String::from_utf8(stdout).unwrap(),
            "/srv/server.properties\n"
        );

        let mut stderr = Vec::new();
        write_path_notices(&mut stderr, &missing_path).unwrap();
        let notice =
            ::console::strip_ansi_codes(&String::from_utf8(stderr).unwrap()).into_owned();
        assert_eq!(notice, "note: configuration file does not exist yet\n");
    }
}
