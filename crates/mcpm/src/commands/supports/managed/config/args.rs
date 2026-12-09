//! Single-tree generic Clap CLI definitions for `mcpm config` and `mcpm node config`.

use std::{ffi::OsStr, path::PathBuf};

use clap::{
    Args, Subcommand, ValueEnum,
    builder::{EnumValueParser, PossibleValue, StyledStr, TypedValueParser},
    error::ErrorKind,
};
use kacco::operations::config::{ConfigTarget, ValueTypeHint};
use kacco_rich::rich;

use crate::{
    help::{self, Help, SubcommandGroups},
    output::shared::config::ShowColumn,
};

/// Canonical categorized subcommand layout shared by `mcpm config` and `mcpm node config`.
pub(crate) const HELP_GROUPS: SubcommandGroups = &[
    ("Inspection", &["show", "get", "validate", "schema", "path"]),
    ("Editing", &["set", "unset", "patch"]),
    ("Other", &["help"]),
];

const VALID_COMMANDS_SUMMARY: &str =
    "show (view), get, set, unset (del, rm), patch, validate (check), schema (fields), path";

/// Domain-specific `[CONF]` positional target enum contract for [`ConfigArgs`].
pub(crate) trait ConfigTargetArg: ValueEnum + Copy + Send + Sync + 'static {
    /// Human-readable summary of valid target names and aliases shown on unknown first token.
    const VALID_TARGETS_SUMMARY: &'static str;

    /// Converts the parsed CLI target token into the Host operation [`ConfigTarget`].
    fn into_target(self) -> ConfigTarget;
}

/// Configuration targets accepted by top-level auto-routing `mcpm config`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum AutoConfigTarget {
    /// `conf.toml` on Minecraft Server, `node.toml` on Velocity Node.
    #[value(name = "conf", alias = "default")]
    Conf,
    /// `launch.toml` (Minecraft Server only).
    #[value(name = "launch")]
    Launch,
    /// `server.properties` (Minecraft Server only).
    #[value(name = "server", alias = "properties")]
    Server,
    /// `velocity.toml` (Velocity Node only).
    #[value(name = "velocity")]
    Velocity,
}

impl ConfigTargetArg for AutoConfigTarget {
    const VALID_TARGETS_SUMMARY: &'static str =
        "conf (default), launch, server (properties), velocity";

    fn into_target(self) -> ConfigTarget {
        match self {
            Self::Conf => ConfigTarget::Conf,
            Self::Launch => ConfigTarget::Launch,
            Self::Server => ConfigTarget::Server,
            Self::Velocity => ConfigTarget::Velocity,
        }
    }
}

/// Configuration targets accepted by `mcpm node config` (excludes Server-only targets at parse time).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum NodeConfigTarget {
    /// `node.toml` in the Velocity Node workspace.
    #[value(name = "conf", aliases = ["default", "node"])]
    Conf,
    /// `velocity.toml` in the Velocity Node working directory.
    #[value(name = "velocity")]
    Velocity,
}

impl ConfigTargetArg for NodeConfigTarget {
    const VALID_TARGETS_SUMMARY: &'static str = "conf (default, node), velocity";

    fn into_target(self) -> ConfigTarget {
        match self {
            Self::Conf => ConfigTarget::Conf,
            Self::Velocity => ConfigTarget::Velocity,
        }
    }
}

/// Value parser for `[CONF]` that lists both valid targets and valid subcommands on unknown tokens.
#[derive(Debug)]
pub(crate) struct ConfigTargetParser<T: ConfigTargetArg> {
    inner: EnumValueParser<T>,
}

impl<T: ConfigTargetArg> Default for ConfigTargetParser<T> {
    fn default() -> Self {
        Self {
            inner: EnumValueParser::new(),
        }
    }
}

impl<T: ConfigTargetArg> Clone for ConfigTargetParser<T> {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl<T: ConfigTargetArg> TypedValueParser for ConfigTargetParser<T> {
    type Value = T;

    fn parse_ref(
        &self,
        cmd: &clap::Command,
        arg: Option<&clap::Arg>,
        value: &OsStr,
    ) -> Result<Self::Value, clap::Error> {
        match self.inner.parse_ref(cmd, arg, value) {
            Ok(target) => Ok(target),
            Err(_) => {
                let raw = value.to_string_lossy();
                let message = format!(
                    "invalid configuration target or subcommand '{raw}'\n  valid targets ([CONF]): {}\n  valid subcommands ([COMMAND]): {VALID_COMMANDS_SUMMARY}",
                    T::VALID_TARGETS_SUMMARY,
                );
                Err(cmd.clone().error(ErrorKind::InvalidValue, message))
            }
        }
    }

    fn possible_values(&self) -> Option<Box<dyn Iterator<Item = PossibleValue> + '_>> {
        self.inner.possible_values()
    }
}

/// Shared single-tree CLI arguments for `mcpm config` and `mcpm node config`.
#[derive(Debug, Args)]
pub(crate) struct ConfigArgs<T: ConfigTargetArg> {
    /// Registered server or node workspace on the selected host (or `@route[/subroute...]` for a cluster child).
    #[arg(
        short = 's',
        long,
        global = true,
        default_value = ".",
        value_name = "PATH",
        help_heading = "Config options"
    )]
    pub(crate) server: PathBuf,

    #[command(flatten)]
    pub(crate) tsv: crate::output::TsvArgs<ShowColumn>,

    /// Target configuration file; defaults to `conf` (`conf.toml` on Server, `node.toml` on Node).
    #[arg(
        value_parser = ConfigTargetParser::<T>::default(),
        value_name = "CONF"
    )]
    pub(crate) target: Option<T>,

    #[command(subcommand)]
    pub(crate) command: Option<ConfigOp>,
}

impl<T: ConfigTargetArg> ConfigArgs<T> {
    /// Returns the resolved [`ConfigTarget`], defaulting to `conf`.
    pub(crate) fn resolved_target(&self) -> ConfigTarget {
        self.target
            .map(ConfigTargetArg::into_target)
            .unwrap_or(ConfigTarget::Conf)
    }
}

/// Applies the shared grouped help layout and explicit `[CONF]` usage template once on the outer adapter.
pub(crate) fn configure_command(
    mut command: clap::Command,
    usage_prefix: String,
    footer: StyledStr,
    target_help: Option<&'static str>,
) -> clap::Command {
    if let Some(help_text) = target_help {
        command = command.mut_arg("target", |arg| arg.help(help_text));
    }
    command = command.override_usage(format!("{usage_prefix} [OPTIONS] [CONF]"));
    help::Layout::new()
        .subcommands(HELP_GROUPS)
        .footer(footer)
        .apply(command)
}

/// Explicit `--type` value override for `config set`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub(crate) enum ValueTypeArg {
    #[default]
    Auto,
    String,
    Int,
    Float,
    Bool,
    Toml,
    Json,
}

impl ValueTypeArg {
    pub(crate) const fn into_hint(self) -> ValueTypeHint {
        match self {
            Self::Auto => ValueTypeHint::Auto,
            Self::String => ValueTypeHint::String,
            Self::Int => ValueTypeHint::Int,
            Self::Float => ValueTypeHint::Float,
            Self::Bool => ValueTypeHint::Bool,
            Self::Toml => ValueTypeHint::Toml,
            Self::Json => ValueTypeHint::Json,
        }
    }
}

/// Subcommands shared by `mcpm config` and `mcpm node config`.
#[derive(Debug, Subcommand)]
pub(crate) enum ConfigOp {
    /// Display the entire configuration file (default when no subcommand is given) (Console, TSV, JSON).
    #[command(alias = "view", after_help = show_after_help())]
    Show(ShowArgs),
    /// Read one or more specific configuration keys by dotted path or shortcut (Console, JSON).
    #[command(after_help = get_after_help())]
    Get(GetArgs),
    /// Atomically assign (`=`), append (`+=`), or remove (`-=`) one or more configuration keys (Console, JSON).
    #[command(after_help = set_after_help())]
    Set(SetArgs),
    /// Atomically remove one or more configuration keys without removing explicit section headers (Console, JSON).
    #[command(aliases = ["del", "rm"], after_help = unset_after_help())]
    Unset(UnsetArgs),
    /// Atomically apply an RFC 7396 JSON Merge Patch document (`null` deletes keys) (Console, JSON).
    #[command(after_help = patch_after_help())]
    Patch(PatchArgs),
    /// Validate one configuration file or every configuration file in the workspace (Console, JSON).
    #[command(alias = "check", after_help = validate_after_help())]
    Validate(ValidateArgs),
    /// Inspect known configuration fields, types, enum values, and shortcuts (Console, JSON).
    #[command(alias = "fields", after_help = schema_after_help())]
    Schema(SchemaArgs),
    /// Print the Host physical file path and existence status of the target configuration file (Console, JSON).
    #[command(after_help = path_after_help())]
    Path,
}

#[derive(Debug, Args, Default)]
pub(crate) struct ShowArgs {
    /// Output the raw file text from disk (Console and JSON only; conflicts with `--tsv`).
    #[arg(long)]
    pub(crate) raw_file: bool,
    /// Reveal redacted secret values such as `rcon.password` in `server.properties`.
    #[arg(long)]
    pub(crate) show_secrets: bool,
    #[command(flatten)]
    pub(crate) tsv: crate::output::TsvArgs<ShowColumn>,
}

#[derive(Debug, Args)]
pub(crate) struct GetArgs {
    /// Configuration keys to read (TOML dotted paths, schema shortcuts, or literal `server.properties` keys).
    #[arg(value_name = "KEY", required_unless_present = "stdin")]
    pub(crate) keys: Vec<String>,
    /// Read one key per non-empty line from standard input.
    #[arg(short = 'i', long)]
    pub(crate) stdin: bool,
    /// Fallback string value returned when a queried key is absent instead of exiting with code `1`.
    #[arg(long, value_name = "VALUE", allow_hyphen_values = true)]
    pub(crate) default: Option<String>,
}

#[derive(Debug, Args)]
pub(crate) struct SetArgs {
    /// Assignments in `KEY=VALUE`, `KEY+=VALUE`, or `KEY-=VALUE` form applied atomically in order.
    #[arg(value_name = "EXPR", required = true)]
    pub(crate) exprs: Vec<String>,
    /// Explicit value parser type (default `auto`; non-`auto` values are rejected for `server.properties`).
    #[arg(
        long = "type",
        value_enum,
        default_value_t = ValueTypeArg::Auto,
        value_name = "TYPE"
    )]
    pub(crate) value_type: ValueTypeArg,
    /// Create a missing external configuration file (`server.properties`, or `velocity.toml` extracted from the Velocity JAR).
    #[arg(long)]
    pub(crate) create: bool,
    /// Override safety guards such as cluster-managed routes in `velocity.toml`.
    #[arg(short = 'f', long)]
    pub(crate) force: bool,
    /// Validate and preview changes without modifying files on disk.
    #[arg(long)]
    pub(crate) dry_run: bool,
    /// Reveal redacted secret values such as `rcon.password` in change records.
    #[arg(long)]
    pub(crate) show_secrets: bool,
}

#[derive(Debug, Args)]
pub(crate) struct UnsetArgs {
    /// Configuration keys to delete (idempotent when a key is absent).
    #[arg(value_name = "KEY", required_unless_present = "stdin")]
    pub(crate) keys: Vec<String>,
    /// Read one key per non-empty line from standard input.
    #[arg(short = 'i', long)]
    pub(crate) stdin: bool,
    /// Override safety guards such as cluster-managed routes in `velocity.toml`.
    #[arg(short = 'f', long)]
    pub(crate) force: bool,
    /// Validate and preview changes without modifying files on disk.
    #[arg(long)]
    pub(crate) dry_run: bool,
}

#[derive(Debug, Args)]
#[command(group(
    clap::ArgGroup::new("patch_source")
        .args(["patch", "file", "stdin"])
        .required(true)
        .multiple(false)
))]
pub(crate) struct PatchArgs {
    /// Inline RFC 7396 JSON Merge Patch object (`null` deletes keys).
    #[arg(value_name = "PATCH")]
    pub(crate) patch: Option<String>,
    /// Read the RFC 7396 JSON Merge Patch object from a local file.
    #[arg(long, value_name = "PATH")]
    pub(crate) file: Option<PathBuf>,
    /// Read the RFC 7396 JSON Merge Patch object from standard input.
    #[arg(short = 'i', long)]
    pub(crate) stdin: bool,
    /// Create a missing external configuration file (`server.properties`, or `velocity.toml` extracted from the Velocity JAR).
    #[arg(long)]
    pub(crate) create: bool,
    /// Override safety guards such as cluster-managed routes in `velocity.toml`.
    #[arg(short = 'f', long)]
    pub(crate) force: bool,
    /// Validate and preview changes without modifying files on disk.
    #[arg(long)]
    pub(crate) dry_run: bool,
    /// Reveal redacted secret values such as `rcon.password` in change records.
    #[arg(long)]
    pub(crate) show_secrets: bool,
}

#[derive(Debug, Args)]
pub(crate) struct ValidateArgs {
    /// Validate every configuration file belonging to the workspace instead of only the selected target.
    #[arg(long)]
    pub(crate) all: bool,
}

#[derive(Debug, Args)]
pub(crate) struct SchemaArgs {
    /// Optional field path prefix or shortcut name to filter displayed fields.
    #[arg(value_name = "PREFIX")]
    pub(crate) prefix: Option<String>,
}

fn show_after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "
            - [Default](primary): supports `console`, `tsv`, `json` (TTY default: `console`; redirected default: `tsv`, respecting `frontend/cli.toml` `[output] non_tty_format`).
            - `--raw-file`: supports `console`, `json` only (`--tsv` exits with code `2`; both TTY and redirected default to plain `console` so redirection exports raw file text directly).
            - In `--tsv` mode, columns are `key`, `value_type`, `value`, `redacted` (use `-H`/`--headers` and `--columns`/`--column`).
            "
        ),
    );
    help.section(
        "Secrets",
        &rich!(
            "`rcon.password` in `server.properties` is redacted as `<redacted>` across all modes (including `--raw-file`) unless `--show-secrets` is passed."
        ),
    );
    help.finish()
}

fn get_after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Fails with exit code `1` and empty stdout if any requested key is absent and `--default` is not set.
            - Explicitly querying `rcon.password` returns the actual password without requiring `--show-secrets`.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "Supports `console` and `json` (TTY and redirected default: `console`; pass `--json` for structured output). `--json` always returns an object with an `entries` array."
        ),
    );
    help.finish()
}

fn set_after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Operators",
        &rich!(
            "
            - `=`: set scalar, replace list (`[...]`), or replace subtable (`{{...}}`).
            - `+=`: append a single item or list to an array.
            - `-=`: remove matching item(s) from an array (idempotent).
            - Passing a non-`auto` `--type` for `server.properties` fails with exit code `2`.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "Supports `console` and `json` (TTY and redirected default: `console`; pass `--json` for structured output). In `json` mode, `running` and `warnings` appear in the stdout object and stderr stays empty on success."
        ),
    );
    help.finish()
}

fn unset_after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Removes only the target key without deleting explicit `[section]` headers.
            - Succeeds idempotently with exit code `0` (`changed: false`) when a key is already absent.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "Supports `console` and `json` (TTY and redirected default: `console`; pass `--json` for structured output)."
        ),
    );
    help.finish()
}

fn patch_after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Applies standard RFC 7396 JSON Merge Patch: nested objects merge recursively, `null` deletes keys, and scalars or arrays replace existing values.
            - For `server.properties`, provide a flat JSON object mapping keys to strings or `null`.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "Supports `console` and `json` (TTY and redirected default: `console`; pass `--json` for structured output)."
        ),
    );
    help.finish()
}

fn validate_after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Read-only validation against the Host configuration rules.
            - When any file is invalid, the full report is still written to stdout and the command exits with code `1`.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "Supports `console` and `json` (TTY and redirected default: `console`; pass `--json` for structured output)."
        ),
    );
    help.finish()
}

fn schema_after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "Supports `console` and `json` (TTY and redirected default: `console`; pass `--json` for structured output)."
        ),
    );
    help.finish()
}

fn path_after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "Supports `console` and `json` (TTY and redirected default: `console`; pass `--json` for structured output). In `console` mode, stdout prints only the file path and stderr emits a `note:` when the file does not yet exist; `--json` reports `exists: false` with empty stderr."
        ),
    );
    help.finish()
}
