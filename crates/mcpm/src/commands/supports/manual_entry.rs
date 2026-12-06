//! Shared Java entry, launch platform, process environment, and ordered argv parsing for manual init commands.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};
use clap::{ArgMatches, Args, Command, FromArgMatches};
use kacco_lib::local::managed::jvm::{JavaEntry, Platform, Process};
use kacco_rich::rich;

use crate::help;

/// Validated manual Java launch entry, process context, and ordered JVM/application arguments.
#[derive(Debug)]
pub(crate) struct ManualLaunchSpec {
    pub(crate) entry: JavaEntry,
    pub(crate) platform: Option<Platform>,
    pub(crate) process: Process,
    pub(crate) jvm_args: Vec<String>,
    pub(crate) app_args: Vec<String>,
}

/// Shared Clap options for manual process environment and ordered JVM/application arguments.
#[derive(Debug)]
pub(crate) struct ManualProcessArgs {
    raw: RawManualProcessArgs,
    java: Vec<(usize, bool, String)>,
    app: Vec<(usize, bool, String)>,
}

impl ManualProcessArgs {
    /// Parses environment assignments and ordered JVM/application arguments into a [`ManualLaunchSpec`].
    pub(crate) fn build(
        self,
        entry: JavaEntry,
        platform: Option<Platform>,
    ) -> Result<ManualLaunchSpec> {
        let environment = parse_launch_env(self.raw.launch_env)?;
        Ok(ManualLaunchSpec {
            entry,
            platform,
            process: Process {
                working_directory: self.raw.launch_cwd,
                environment,
            },
            jvm_args: argv(self.java, "--java-args")?,
            app_args: argv(self.app, "--app-args")?,
        })
    }
}

impl FromArgMatches for ManualProcessArgs {
    fn from_arg_matches(matches: &ArgMatches) -> clap::error::Result<Self> {
        let mut raw = RawManualProcessArgs::from_arg_matches(matches)?;
        let java = ordered(
            matches,
            "java_args",
            std::mem::take(&mut raw.java_args),
            "java_arg",
            std::mem::take(&mut raw.java_arg),
        );
        let app = ordered(
            matches,
            "app_args",
            std::mem::take(&mut raw.app_args),
            "app_arg",
            std::mem::take(&mut raw.app_arg),
        );
        Ok(Self { raw, java, app })
    }

    fn update_from_arg_matches(&mut self, matches: &ArgMatches) -> clap::error::Result<()> {
        *self = Self::from_arg_matches(matches)?;
        Ok(())
    }
}

impl Args for ManualProcessArgs {
    fn augment_args(command: Command) -> Command {
        RawManualProcessArgs::augment_args(command)
    }

    fn augment_args_for_update(command: Command) -> Command {
        RawManualProcessArgs::augment_args_for_update(command)
    }
}

/// Standard help text for `-e`/`--entry`.
pub(crate) fn entry_help() -> clap::builder::StyledStr {
    help::inline(&rich!(
        "Java entry: `jar@PATH`, `class@MAIN_CLASS`, or `module@MODULE[[:MAIN_CLASS]]`"
    ))
}

/// Standard help text for `--launch-platform`.
pub(crate) fn launch_platform_help() -> clap::builder::StyledStr {
    help::inline(&rich!(
        "Source platform of the Java launch: `unix` or `windows`"
    ))
}

/// Parses `jar@PATH`, `class@MAIN_CLASS`, or `module@MODULE[:MAIN_CLASS]`.
pub(crate) fn parse_entry(argument: &str) -> Result<JavaEntry> {
    let (kind, value) = argument
        .split_once('@')
        .context("entry must be jar@PATH, class@MAIN_CLASS, or module@MODULE[:MAIN_CLASS]")?;
    ensure!(!value.trim().is_empty(), "entry value must not be empty");
    Ok(match kind {
        "jar" => JavaEntry::Jar { path: value.into() },
        "class" => JavaEntry::Class {
            main_class: value.into(),
        },
        "module" => {
            let (module, main_class) = if let Some((module, class)) = value.split_once(':') {
                ensure!(
                    !module.trim().is_empty() && !class.trim().is_empty(),
                    "module and main class must not be empty"
                );
                (module, Some(class.into()))
            } else {
                (value, None)
            };
            JavaEntry::Module {
                module: module.into(),
                main_class,
            }
        }
        _ => bail!("unknown entry type {kind:?}; expected jar, class, or module"),
    })
}

/// Parses `unix` or `windows` for `--launch-platform`.
pub(crate) fn parse_launch_platform(value: &str) -> Result<Platform> {
    match value {
        "unix" => Ok(Platform::Unix),
        "windows" => Ok(Platform::Windows),
        _ => bail!("launch platform must be unix or windows"),
    }
}

/// Parses repeated `NAME=VALUE` `--launch-env` entries, rejecting missing `=` or duplicate keys.
pub(crate) fn parse_launch_env(assignments: Vec<String>) -> Result<BTreeMap<String, String>> {
    let mut environment = BTreeMap::new();
    for assignment in assignments {
        let (name, value) = assignment
            .split_once('=')
            .context("--launch-env requires NAME=VALUE")?;
        ensure!(
            environment
                .insert(name.to_owned(), value.to_owned())
                .is_none(),
            "repeated --launch-env variable {name:?}"
        );
    }
    Ok(environment)
}

/// Reconstructs CLI argument order across a shell-split option and its verbatim single-arg sibling.
pub(crate) fn ordered(
    matches: &ArgMatches,
    grouped_id: &str,
    grouped: Vec<String>,
    single_id: &str,
    single: Vec<String>,
) -> Vec<(usize, bool, String)> {
    let mut ordered = Vec::with_capacity(grouped.len() + single.len());
    for (id, split, values) in [(grouped_id, true, grouped), (single_id, false, single)] {
        if let Some(indices) = matches.indices_of(id) {
            ordered.extend(
                indices
                    .zip(values)
                    .map(|(index, value)| (index, split, value)),
            );
        }
    }
    ordered.sort_unstable_by_key(|(index, _, _)| *index);
    ordered
}

/// Expands ordered `(index, split, value)` tuples into a flat argument list.
pub(crate) fn argv(input: Vec<(usize, bool, String)>, option: &str) -> Result<Vec<String>> {
    let mut result = Vec::new();
    for (_, split, value) in input {
        if split {
            result.extend(
                shlex::split(&value).with_context(|| format!("invalid quoting in {option}"))?,
            );
        } else {
            result.push(value);
        }
    }
    Ok(result)
}

#[derive(Debug, Args)]
struct RawManualProcessArgs {
    /// Java working directory relative to the workspace root.
    #[arg(
        long,
        value_name = "PATH",
        requires = "entry",
        help_heading = "Manual launch options"
    )]
    launch_cwd: Option<String>,
    /// Set one Java process environment variable; repeat for multiple variables.
    #[arg(
        long,
        value_name = "NAME=VALUE",
        requires = "entry",
        help_heading = "Manual launch options"
    )]
    launch_env: Vec<String>,
    /// Add JVM arguments split using shell quoting rules.
    #[arg(
        long,
        value_name = "ARGS",
        allow_hyphen_values = true,
        requires = "entry",
        help_heading = "Manual launch options"
    )]
    java_args: Vec<String>,
    /// Add one JVM argument verbatim; repeat for multiple arguments.
    #[arg(
        long,
        value_name = "ARG",
        allow_hyphen_values = true,
        requires = "entry",
        help_heading = "Manual launch options"
    )]
    java_arg: Vec<String>,
    /// Add application arguments split using shell quoting rules.
    #[arg(
        long,
        value_name = "ARGS",
        allow_hyphen_values = true,
        requires = "entry",
        help_heading = "Manual launch options"
    )]
    app_args: Vec<String>,
    /// Add one application argument verbatim; repeat for multiple arguments.
    #[arg(
        long,
        value_name = "ARG",
        allow_hyphen_values = true,
        requires = "entry",
        help_heading = "Manual launch options"
    )]
    app_arg: Vec<String>,
}
