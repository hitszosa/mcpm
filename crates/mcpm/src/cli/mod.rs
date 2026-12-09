//! Shared Clap options and typed parsing for each executable's command root.

use std::{ffi::OsString, process::ExitCode};

use clap::{
    ArgMatches, Args, ColorChoice, CommandFactory, FromArgMatches, Parser,
    builder::{EnumValueParser, TypedValueParser},
    error::ErrorKind,
    parser::ValueSource,
};

use crate::{
    commands::Command,
    output::{OutputFormat, ToJson},
    program::Program,
    ssh::SshArgs,
};

pub(crate) mod mirror;
mod roots;

/// Result of CLI parsing, keeping help/version/usage exits inside `app::run`.
pub(crate) enum ParseOutcome {
    Parsed(Invocation),
    Exit(ExitCode),
}

/// Parses the actual root directly; no synthetic command components enter argv.
pub(crate) fn parse(program: Program, args: Vec<OsString>, color: ColorChoice) -> ParseOutcome {
    match try_parse(program, args, color) {
        Ok(invocation) => ParseOutcome::Parsed(invocation),
        Err(error) => {
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) {
                let _ = error.print();
                return ParseOutcome::Exit(ExitCode::SUCCESS);
            }
            if crate::output::is_json_mode() {
                let mut stderr = std::io::stderr().lock();
                let _ = crate::output::shared::error::write_envelope(&mut stderr, error.to_json());
            } else {
                let _ = error.print();
            }
            ParseOutcome::Exit(ExitCode::from(2))
        }
    }
}

/// Typed parse returning [`clap::Error`] directly so callers and tests can inspect failures.
pub(crate) fn try_parse(
    program: Program,
    args: Vec<OsString>,
    color: ColorChoice,
) -> Result<Invocation, clap::Error> {
    let mut command = command(program, color);
    let matches = command.try_get_matches_from_mut(args)?;
    let mut invocation = match program {
        Program::Mcpm | Program::McpmServer => parse_root::<roots::ServerRootArgs>(&matches)?,
        Program::Mcpmc | Program::McpmClient => parse_root::<roots::ClientRootArgs>(&matches)?,
        Program::McpmTools => parse_root::<roots::ToolsRootArgs>(&matches)?,
    };
    if let Err(conflict) = invocation.common.format.validate_exclusive() {
        return Err(command.error(ErrorKind::ArgumentConflict, conflict));
    }
    // Clap validates env values per subcommand before propagating explicit global options.
    if matches.value_source("log_level") != Some(ValueSource::CommandLine)
        && let Some(value) = std::env::var_os("MCPM_LOG_LEVEL")
    {
        let arg = command
            .get_arguments()
            .find(|arg| arg.get_id() == "log_level");
        invocation.common.log_level = Some(
            EnumValueParser::new().parse_ref(&command, arg, &value)?,
        );
    }
    Ok(invocation)
}

/// The same native command schema used for parsing and recursive help output.
pub(crate) fn command(program: Program, color: ColorChoice) -> clap::Command {
    let root = match program {
        Program::Mcpm | Program::McpmServer => root_command::<roots::ServerRootArgs>(),
        Program::Mcpmc | Program::McpmClient => root_command::<roots::ClientRootArgs>(),
        Program::McpmTools => root_command::<roots::ToolsRootArgs>(),
    };
    let root = crate::help::apply_theme(root);
    let root = match program {
        Program::Mcpm | Program::McpmServer => crate::commands::server::configure(root, &[]),
        Program::McpmTools => {
            let globals: Vec<_> = root
                .get_arguments()
                .filter(|arg| arg.is_global_set())
                .cloned()
                .collect();
            root.mut_subcommand("server", |server| {
                crate::commands::server::configure(server, &globals)
            })
            .mut_subcommand("node", |node| {
                crate::commands::node::configure(node, &globals)
            })
        }
        Program::Mcpmc | Program::McpmClient => root,
    };
    root.name(program.name())
        .bin_name(program.name())
        .color(color)
}

fn root_command<R: Root>() -> clap::Command {
    Cli::<R>::command().about(R::ABOUT)
}

fn parse_root<R: Root>(matches: &ArgMatches) -> Result<Invocation, clap::Error> {
    let cli = Cli::<R>::from_arg_matches(matches)?;
    Ok(cli.root.into_invocation(cli.common))
}

#[derive(Parser, Debug)]
#[command(version = crate::build_info::VERSION, long_version = crate::build_info::long_version())]
struct Cli<R: Args> {
    #[command(flatten)]
    common: CommonArgs,
    #[command(flatten)]
    root: R,
}

/// Mutually exclusive global output format selection shared by every executable.
#[derive(Args, Debug, Clone, Copy, Default)]
#[command(group(
    clap::ArgGroup::new("output_format")
        .args(["format", "tui", "console", "tsv", "json"])
        .multiple(false)
))]
pub(crate) struct FormatArgs {
    /// Select output format; defaults to TUI/Console on a terminal and TSV/plain Console when redirected.
    #[arg(
        long,
        global = true,
        value_enum,
        value_name = "FORMAT",
        conflicts_with_all = ["tui", "console", "tsv", "json"],
        help_heading = crate::output::OUTPUT_OPTIONS_HEADING
    )]
    pub(crate) format: Option<OutputFormat>,
    /// Use interactive TUI mode (alias for --format tui).
    #[arg(
        long,
        global = true,
        conflicts_with_all = ["format", "console", "tsv", "json"],
        help_heading = crate::output::OUTPUT_OPTIONS_HEADING
    )]
    pub(crate) tui: bool,
    /// Use human-readable Console mode without TUI (alias for --format console).
    #[arg(
        long,
        global = true,
        conflicts_with_all = ["format", "tui", "tsv", "json"],
        help_heading = crate::output::OUTPUT_OPTIONS_HEADING
    )]
    pub(crate) console: bool,
    /// Emit tab-separated rows for scripts and pipelines (alias for --format tsv).
    #[arg(
        long,
        global = true,
        conflicts_with_all = ["format", "tui", "console", "json"],
        help_heading = crate::output::OUTPUT_OPTIONS_HEADING
    )]
    pub(crate) tsv: bool,
    /// Emit structured JSON on stdout and JSON errors on stderr (alias for --format json).
    #[arg(
        long,
        global = true,
        conflicts_with_all = ["format", "tui", "console", "tsv"],
        help_heading = crate::output::OUTPUT_OPTIONS_HEADING
    )]
    pub(crate) json: bool,
}

impl FormatArgs {
    /// Rejects conflicting format flags supplied across different subcommand levels
    /// (for example `mcpm --json status --tsv`).
    fn validate_exclusive(self) -> Result<(), String> {
        let mut active = Vec::new();
        if self.format.is_some() {
            active.push("--format");
        }
        if self.tui {
            active.push("--tui");
        }
        if self.console {
            active.push("--console");
        }
        if self.tsv {
            active.push("--tsv");
        }
        if self.json {
            active.push("--json");
        }
        if active.len() > 1 {
            return Err(format!(
                "the argument '{}' cannot be used with '{}'",
                active[0], active[1]
            ));
        }
        Ok(())
    }

    /// Returns the explicitly requested CLI output format, if any flag was supplied.
    pub(crate) fn requested(self) -> Option<OutputFormat> {
        if let Some(format) = self.format {
            Some(format)
        } else if self.tui {
            Some(OutputFormat::Tui)
        } else if self.console {
            Some(OutputFormat::Console)
        } else if self.tsv {
            Some(OutputFormat::Tsv)
        } else if self.json {
            Some(OutputFormat::Json)
        } else {
            None
        }
    }
}

/// Options shared by every executable and inherited by every command.
#[derive(Args, Debug)]
pub(crate) struct CommonArgs {
    #[command(flatten)]
    pub(crate) format: FormatArgs,
    /// Diagnostic log level on stderr; falls back to MCPM_LOG_LEVEL, then frontend/cli.toml.
    #[arg(long, global = true, value_enum, help_heading = "Global options")]
    pub(crate) log_level: Option<crate::logging::LogLevel>,
}

/// Remote log presentation, available to the server and tools roots.
#[derive(Args, Debug)]
struct RemoteLogArgs {
    /// Show remote logs on stderr, filtered by --log-level; remote errors are always shown.
    #[arg(long, global = true, help_heading = "Global options")]
    remote_logs: bool,
}

/// Converts root-specific options into one startup invocation.
trait Root: Args {
    const ABOUT: &'static str;
    fn into_invocation(self, common: CommonArgs) -> Invocation;
}

/// Normalized startup options; command schemas remain owned by their command modules.
#[derive(Debug)]
pub(crate) struct Invocation {
    pub(crate) common: CommonArgs,
    pub(crate) command: Command,
    pub(crate) ssh: SshArgs,
    pub(crate) remote_logs: bool,
}

#[cfg(test)]
mod tests {
    use std::sync::Once;

    use super::*;

    fn init_roots() {
        static INIT: Once = Once::new();
        INIT.call_once(|| crate::program::CommandRoots::init(Program::Mcpm));
    }

    #[test]
    fn all_program_command_trees_have_valid_non_conflicting_clap_schemas() {
        init_roots();
        for program in [
            Program::Mcpm,
            Program::McpmServer,
            Program::Mcpmc,
            Program::McpmClient,
            Program::McpmTools,
        ] {
            command(program, ColorChoice::Never).debug_assert();
        }

        let mut mcpm = command(Program::Mcpm, ColorChoice::Never);
        mcpm.build();
        let server_stash = mcpm
            .find_subcommand_mut("stash")
            .expect("mcpm must expose stash subcommand");
        let stash_help = server_stash.render_long_help().to_string();
        assert!(stash_help.contains("Snapshots:"));
        assert!(stash_help.contains("Inspection:"));
        assert!(stash_help.contains("Scope:"));
        assert!(stash_help.contains("Modes:"));
    }

    #[test]
    fn dep_graph_cli_boundaries_exclusivity_aliases_and_parallelism_flags() {
        init_roots();
        let parse = |program: Program, argv: &[&str]| {
            command(program, ColorChoice::Never).try_get_matches_from(argv)
        };

        // Server dep-graph removed `test`; standalone uses `stats`.
        assert!(parse(Program::Mcpm, &["mcpm", "mods", "dep-graph", "test", "g.json"]).is_err());
        assert!(parse(Program::McpmTools, &["mcpm-tools", "mods", "dep-graph", "stats"]).is_ok());
        assert!(
            parse(
                Program::McpmTools,
                &["mcpm-tools", "mods", "dep-graph", "stats", "-", "-H"]
            )
            .is_ok()
        );

        // `-i` / `--from-file` conflicts with live options on both server and standalone.
        assert!(
            parse(
                Program::Mcpm,
                &["mcpm", "mods", "dep-graph", "view", "-i", "g.json", "-s", "."]
            )
            .is_err()
        );
        assert!(
            parse(
                Program::Mcpm,
                &[
                    "mcpm",
                    "mods",
                    "dep-graph",
                    "view",
                    "-i",
                    "g.json",
                    "--no-cache"
                ]
            )
            .is_err()
        );
        assert!(
            parse(
                Program::McpmTools,
                &[
                    "mcpm-tools",
                    "mods",
                    "dep-graph",
                    "view",
                    "-i",
                    "g.json",
                    "-d",
                    "."
                ]
            )
            .is_err()
        );
        assert!(
            parse(
                Program::McpmTools,
                &[
                    "mcpm-tools",
                    "mods",
                    "dep-graph",
                    "view",
                    "-i",
                    "g.json",
                    "-l",
                    "fabric"
                ]
            )
            .is_err()
        );
        assert!(
            parse(
                Program::McpmTools,
                &[
                    "mcpm-tools",
                    "mods",
                    "dep-graph",
                    "view",
                    "-i",
                    "g.json",
                    "--no-cache"
                ]
            )
            .is_err()
        );

        // `--input` alias stays compatible, and `-p` (--problem) coexists with `--parallelism`.
        assert!(
            parse(
                Program::Mcpm,
                &["mcpm", "mods", "dep-graph", "view", "--input", "g.json"]
            )
            .is_ok()
        );
        assert!(
            parse(
                Program::McpmTools,
                &[
                    "mcpm-tools",
                    "mods",
                    "dep-graph",
                    "view",
                    "--input",
                    "g.json"
                ]
            )
            .is_ok()
        );
        assert!(
            parse(
                Program::Mcpm,
                &[
                    "mcpm",
                    "mods",
                    "dep-graph",
                    "view",
                    "-s",
                    ".",
                    "-p",
                    "--parallelism",
                    "4"
                ]
            )
            .is_ok()
        );
        assert!(
            parse(
                Program::McpmTools,
                &[
                    "mcpm-tools",
                    "mods",
                    "dep-graph",
                    "view",
                    "-d",
                    ".",
                    "-p",
                    "--parallelism",
                    "4"
                ]
            )
            .is_ok()
        );
    }

    #[test]
    fn node_cli_accepts_velocity_options_and_excludes_server_only_flags() {
        init_roots();
        let parse = |program: Program, argv: &[&str]| {
            command(program, ColorChoice::Never).try_get_matches_from(argv)
        };

        assert!(
            parse(
                Program::Mcpm,
                &[
                    "mcpm",
                    "launch",
                    "./proxy",
                    "--no-cluster",
                    "-D",
                    "-w",
                    "done",
                    "--wait-timeout",
                    "30s"
                ]
            )
            .is_ok()
        );
        assert!(parse(Program::Mcpm, &["mcpm", "launch", "@subnode1/server4", "-D"]).is_ok());
        assert!(parse(Program::Mcpm, &["mcpm", "launch", "-A", "https://example.com/"]).is_ok());
        assert!(parse(Program::Mcpm, &["mcpm", "stash", "-s", "./server", "list"]).is_ok());
        assert!(parse(Program::Mcpm, &["mcpm", "stash", "list", "-s", "@server1"]).is_ok());
        assert!(parse(Program::Mcpm, &["mcpm", "exec", "-s", "@server1", "list"]).is_ok());
        // Managed lifecycle commands take positional `[PATH]` and no longer define `-s`/`--server`;
        // `--interval` is only accepted with `status -d` and requires >= 100ms.
        for rejected in [
            vec!["mcpm", "launch", "-s", "./proxy"],
            vec!["mcpm", "attach", "-s", "./proxy"],
            vec!["mcpm", "status", "-s", "./proxy"],
            vec!["mcpm", "reload", "-s", "./proxy"],
            vec!["mcpm", "logs", "-s", "./proxy"],
            vec!["mcpm", "stop", "-s", "./proxy"],
            vec!["mcpm", "kill", "-s", "./proxy"],
            vec!["mcpm", "wait", "-s", "./proxy", "-u", "done"],
            vec!["mcpm", "launch", "--attach"],
            vec!["mcpm", "launch", "--interval", "500ms"],
            vec!["mcpm", "status", "--interval", "500ms"],
            vec!["mcpm", "status", "-d", "--interval", "50ms"],
        ] {
            assert!(
                parse(Program::Mcpm, &rejected).is_err(),
                "expected {rejected:?} to fail"
            );
        }
        assert!(
            parse(
                Program::Mcpm,
                &[
                    "mcpm",
                    "status",
                    "./proxy",
                    "-d",
                    "--interval",
                    "500ms",
                    "--no-graph",
                    "--console",
                    "-H"
                ]
            )
            .is_ok()
        );
        assert!(parse(Program::Mcpm, &["mcpm", "reload", "./proxy", "--no-start"]).is_ok());
        assert!(parse(Program::Mcpm, &["mcpm", "stop", "./proxy", "-w", "all", "-t", "30s", "--kill-on-timeout"]).is_ok());
        assert!(parse(Program::Mcpm, &["mcpm", "stop", "./server", "-w", "self"]).is_ok());
        assert!(parse(Program::Mcpm, &["mcpm", "stop", "./server", "-w", "none"]).is_ok());
        assert!(parse(Program::Mcpm, &["mcpm", "stop", "./server", "-W"]).is_ok());
        assert!(parse(Program::Mcpm, &["mcpm", "stop", "./proxy", "-W", "-w", "all"]).is_err());
        assert!(parse(Program::McpmServer, &["mcpm-server", "reload", "./proxy", "--no-start"]).is_ok());
        for (program, prefix) in [
            (Program::Mcpm, vec!["mcpm", "node"]),
            (Program::McpmServer, vec!["mcpm-server", "node"]),
            (Program::McpmTools, vec!["mcpm-tools", "node"]),
        ] {
            let argv = |rest: &[&'static str]| {
                prefix
                    .iter()
                    .copied()
                    .chain(rest.iter().copied())
                    .collect::<Vec<_>>()
            };
            assert!(parse(program, &argv(&["new", "./proxy", "-v", "4.3.1", "-b", "45", "-y"])).is_ok());
            assert!(parse(program, &argv(&["init", "./proxy", "-v", "4.3.1", "-e", "jar@velocity.jar", "-c", "port=25577"])).is_ok());
            assert!(parse(program, &argv(&["init", "./proxy", "--unrecognized"])).is_ok());
            assert!(parse(program, &argv(&["info", "./proxy", "--full-command"])).is_ok());
            assert!(parse(program, &argv(&["launch", "./proxy", "--no-cluster", "-j", "java", "-m", "512M:1G", "-G", "g1", "-p", "25577", "-E", "-Dfoo=1", "-A", "https://auth.example/", "--auth-jar-policy", "local", "--mirrors", "official", "--mirror-timeout", "5", "-D", "-w", "done", "--wait-timeout", "30s"])).is_ok());
            assert!(parse(program, &argv(&["status", "./proxy", "-d", "--interval", "500ms", "--no-graph", "--console", "-H"])).is_ok());
            assert!(parse(program, &argv(&["reload", "./proxy", "--no-start"])).is_ok());
            assert!(parse(program, &argv(&["stop", "./proxy", "-w", "all", "-t", "30s"])).is_ok());
            assert!(parse(program, &argv(&["stop", "./proxy", "-w", "self"])).is_ok());
            assert!(parse(program, &argv(&["stop", "./proxy", "-w", "none"])).is_ok());
            assert!(parse(program, &argv(&["stop", "./proxy", "-W"])).is_ok());
            assert!(parse(program, &argv(&["wait", "./proxy", "-u", "done"])).is_ok());
            assert!(parse(program, &argv(&["wait", "./proxy", "-u", "exited"])).is_ok());

            // Server-only flags and invalid status flags must fail on explicit `node` subcommands.
            for rejected in [
                vec!["new", "./proxy", "--eula"],
                vec!["new", "./proxy", "--loader", "paper"],
                vec!["init", "./proxy", "--start-script", "run.sh"],
                vec!["init", "./proxy", "--rcon"],
                vec!["info", "./proxy", "-u"],
                vec!["launch", "./proxy", "-c", "rcon"],
                vec!["launch", "./proxy", "--world", "world"],
                vec!["launch", "./proxy", "-D", "-w", "rcon"],
                vec!["launch", "./proxy", "--attach"],
                vec!["launch", "./proxy", "--interval", "500ms"],
                vec!["launch", "-s", "./proxy"],
                vec!["status", "./proxy", "--interval", "500ms"],
                vec!["status", "./proxy", "-d", "--interval", "50ms"],
                vec!["exec", "-s", "./proxy", "-i", "-r"],
                vec!["stop", "./proxy", "-W", "-w", "self"],
                vec!["stop", "./proxy", "-w", "done"],
                vec!["wait", "./proxy", "-u", "rcon"],
            ] {
                assert!(
                    parse(program, &argv(&rejected)).is_err(),
                    "expected {program:?} {rejected:?} to fail"
                );
            }

            // `node exec` uses trailing_var_arg + allow_hyphen_values, so also verify its
            // schema directly exposes no RCON or channel flags.
            let mut tree = command(program, ColorChoice::Never);
            tree.build();
            let node_exec = tree
                .find_subcommand("node")
                .expect("program must expose node")
                .find_subcommand("exec")
                .expect("node must expose exec");
            assert!(
                node_exec.get_arguments().all(|arg| {
                    arg.get_short() != Some('r')
                        && arg.get_long() != Some("require-rcon")
                        && arg.get_short() != Some('c')
                        && arg.get_long() != Some("channel")
                }),
                "{program:?} node exec must not define RCON or channel flags"
            );
        }
    }

    #[test]
    fn format_args_exclusivity_legacy_flag_removal_and_clap_json_error() {
        init_roots();
        let parse = |program: Program, argv: &[&str]| {
            let os = argv.iter().map(OsString::from).collect();
            try_parse(program, os, ColorChoice::Never)
        };

        // Mutually exclusive format flags are rejected at root, subcommand, and split positions.
        for conflicted in [
            vec!["mcpm", "--json", "--tsv", "status"],
            vec!["mcpm", "status", "--json", "--tsv"],
            vec!["mcpm", "--json", "status", "--tsv"],
            vec!["mcpm", "status", "--format", "json", "--console"],
            vec!["mcpm", "--format=tui", "--tsv", "status"],
        ] {
            let err = parse(Program::Mcpm, &conflicted).unwrap_err();
            assert_eq!(
                err.kind(),
                ErrorKind::ArgumentConflict,
                "expected ArgumentConflict for {conflicted:?}, got {err}"
            );
        }
        assert_eq!(
            parse(
                Program::McpmTools,
                &["mcpm-tools", "server", "status", "--format", "json", "--console"]
            )
            .unwrap_err()
            .kind(),
            ErrorKind::ArgumentConflict
        );

        // Single format flags resolve cleanly on both root and subcommand positions.
        assert_eq!(
            parse(Program::Mcpm, &["mcpm", "status", "--json"])
                .unwrap()
                .common
                .format
                .requested(),
            Some(OutputFormat::Json)
        );
        assert_eq!(
            parse(Program::Mcpm, &["mcpm", "--format", "tsv", "status"])
                .unwrap()
                .common
                .format
                .requested(),
            Some(OutputFormat::Tsv)
        );

        // Legacy `--raw` and all `--no-ui` / `-N` flags are removed.
        for (program, removed) in [
            (Program::Mcpm, vec!["mcpm", "--raw", "status"]),
            (Program::Mcpm, vec!["mcpm", "launch", "--no-ui"]),
            (Program::Mcpm, vec!["mcpm", "attach", "--no-ui"]),
            (Program::Mcpm, vec!["mcpm", "status", "-d", "--no-ui"]),
            (Program::Mcpm, vec!["mcpm", "node", "launch", "--no-ui"]),
            (Program::Mcpm, vec!["mcpm", "node", "attach", "--no-ui"]),
            (Program::Mcpm, vec!["mcpm", "node", "status", "-d", "--no-ui"]),
            (Program::Mcpm, vec!["mcpm", "mods", "list", "--no-ui"]),
            (Program::Mcpm, vec!["mcpm", "mods", "list", "-N"]),
            (Program::Mcpm, vec!["mcpm", "mods", "source", "search", "foo", "--no-ui"]),
            (Program::Mcpm, vec!["mcpm", "mods", "source", "files", "foo", "--no-ui"]),
            (Program::McpmTools, vec!["mcpm-tools", "customize", "--no-ui"]),
            (Program::McpmTools, vec!["mcpm-tools", "customize", "-N"]),
            (Program::McpmTools, vec!["mcpm-tools", "debug", "palette", "--no-ui"]),
        ] {
            let err = parse(program, &removed).unwrap_err();
            assert_eq!(
                err.kind(),
                ErrorKind::UnknownArgument,
                "expected UnknownArgument for removed flag {removed:?}, got {err}"
            );
        }

        // Clap error under `--json` serializes into a valid single-line JsonErrorEnvelope.
        let clap_err = parse(Program::Mcpm, &["mcpm", "--json", "--not-a-flag"]).unwrap_err();
        let json_line =
            crate::output::json::to_line(&crate::output::shared::error::json::Envelope {
                error: clap_err.to_json(),
            })
            .unwrap();
        assert!(!json_line.contains('\n'));
        let parsed: serde_json::Value = serde_json::from_str(&json_line).unwrap();
        assert_eq!(parsed["error"]["remote"], false);
        assert!(
            parsed["error"]["message"]
                .as_str()
                .unwrap()
                .contains("--not-a-flag")
        );
        assert!(parsed["error"]["causes"].is_array());
        assert!(parsed["error"]["branches"].is_array());
        // Clap missing-subcommand help error (e.g. `MCPM_FORMAT=json mcpm`) emits a concise
        // message instead of dumping the full help screen into `causes`.
        let missing_sub = parse(Program::Mcpm, &["mcpm"]).unwrap_err();
        assert_eq!(
            missing_sub.kind(),
            ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
        );
        let missing_json =
            crate::output::json::to_line(&crate::output::shared::error::json::Envelope {
                error: missing_sub.to_json(),
            })
            .unwrap();
        assert!(!missing_json.contains('\n'));
        let missing_parsed: serde_json::Value = serde_json::from_str(&missing_json).unwrap();
        assert_eq!(missing_parsed["error"]["remote"], false);
        assert_eq!(
            missing_parsed["error"]["message"],
            "missing required subcommand or argument"
        );
        assert_eq!(missing_parsed["error"]["causes"], serde_json::json!([]));
        assert_eq!(
            missing_parsed["error"]["tips"],
            serde_json::json!(["Run with '--help' for usage."])
        );
    }

    #[test]
    fn config_cli_single_tree_parsing_format_compatibility_and_domain_isolation() {
        init_roots();
        let parse = |program: Program, argv: &[&str]| {
            let os = argv.iter().map(OsString::from).collect();
            try_parse(program, os, ColorChoice::Never)
        };

        // Top-level `mcpm config` single-tree parsing across bare, target-only, op-only,
        // target+op, aliases, global flags, and Output options.
        for accepted in [
            vec!["mcpm", "config"],
            vec!["mcpm", "config", "--tsv", "-H"],
            vec!["mcpm", "config", "--tsv", "-H", "--columns", "key,value"],
            vec!["mcpm", "config", "--column", "key", "--column", "value_type"],
            vec!["mcpm", "config", "-s", "./server", "server"],
            vec!["mcpm", "config", "default", "view", "--json"],
            vec!["mcpm", "config", "properties", "show", "--raw-file", "--show-secrets"],
            vec!["mcpm", "config", "launch", "get", "entry.path"],
            vec!["mcpm", "config", "get", "port", "--default", "-1"],
            vec!["mcpm", "config", "get", "-i"],
            vec!["mcpm", "config", "server", "get", "online-mode", "rcon.password"],
            vec!["mcpm", "config", "set", "port=25566", "jvm.extraArguments+=-Dfoo=1"],
            vec!["mcpm", "config", "velocity", "set", "show-max-players=500", "--type", "int", "--create", "-f", "--dry-run"],
            vec!["mcpm", "config", "unset", "server.port"],
            vec!["mcpm", "config", "del", "-i", "--dry-run"],
            vec!["mcpm", "config", "server", "rm", "motd"],
            vec!["mcpm", "config", "patch", r#"{"server":{"port":25570}}"#],
            vec!["mcpm", "config", "patch", "--file", "patch.json", "--dry-run"],
            vec!["mcpm", "config", "patch", "-i", "--create", "-f"],
            vec!["mcpm", "config", "validate"],
            vec!["mcpm", "config", "check", "--all", "--json"],
            vec!["mcpm", "config", "schema"],
            vec!["mcpm", "config", "fields", "jvm"],
            vec!["mcpm", "config", "path", "--json"],
            vec!["mcpm", "--format", "json", "config", "server", "path"],
            vec!["mcpm", "config", "-s", "@lobby", "server", "get", "motd"],
        ] {
            assert!(
                parse(Program::Mcpm, &accepted).is_ok(),
                "expected {accepted:?} to parse cleanly"
            );
        }

        // Global FormatArgs exclusivity works inside `config` subcommands too.
        assert_eq!(
            parse(Program::Mcpm, &["mcpm", "config", "--json", "show", "--tsv"])
                .unwrap_err()
                .kind(),
            ErrorKind::ArgumentConflict
        );

        // Non-TSV `config` subcommands must NOT expose or accept `-H`/`--headers`/`--columns`/`--column`.
        for rejected_tsv in [
            vec!["mcpm", "config", "get", "server.port", "-H"],
            vec!["mcpm", "config", "get", "server.port", "--columns", "key"],
            vec!["mcpm", "config", "set", "server.port=25566", "-H"],
            vec!["mcpm", "config", "unset", "server.port", "--column", "key"],
            vec!["mcpm", "config", "patch", "{}", "--headers"],
            vec!["mcpm", "config", "validate", "-H"],
            vec!["mcpm", "config", "schema", "--columns", "key"],
            vec!["mcpm", "config", "path", "-H"],
            vec!["mcpm", "node", "config", "path", "--columns", "key"],
        ] {
            assert_eq!(
                parse(Program::Mcpm, &rejected_tsv).unwrap_err().kind(),
                ErrorKind::UnknownArgument,
                "expected {rejected_tsv:?} to reject TSV flag"
            );
        }

        // `config show` still accepts `-H`/`--columns`/`--column` both on root and on `show`.
        for accepted_show_tsv in [
            vec!["mcpm", "config", "show", "--tsv", "-H", "--columns", "key,value"],
            vec!["mcpm", "config", "launch", "show", "-H", "--column", "key"],
        ] {
            assert!(
                parse(Program::Mcpm, &accepted_show_tsv).is_ok(),
                "expected {accepted_show_tsv:?} to parse cleanly"
            );
        }

        // `patch` requires exactly one mutually exclusive source (`PATCH`, `--file`, `-i/--stdin`).
        for bad_patch in [
            vec!["mcpm", "config", "patch"],
            vec!["mcpm", "config", "patch", "{}", "--stdin"],
            vec!["mcpm", "config", "patch", "--file", "a.json", "-i"],
        ] {
            assert!(
                parse(Program::Mcpm, &bad_patch).is_err(),
                "expected {bad_patch:?} to fail"
            );
        }

        // Unknown first token lists both valid `[CONF]` targets and valid `[COMMAND]` subcommands.
        let unknown_err = parse(Program::Mcpm, &["mcpm", "config", "bogus"])
            .unwrap_err()
            .to_string();
        assert!(unknown_err.contains("conf"), "error missing targets: {unknown_err}");
        assert!(unknown_err.contains("show"), "error missing subcommands: {unknown_err}");
        assert!(unknown_err.contains("patch"), "error missing subcommands: {unknown_err}");

        // Domain isolation on `node config` across all 3 binaries that expose `node`.
        for (program, prefix) in [
            (Program::Mcpm, vec!["mcpm", "node", "config"]),
            (Program::McpmServer, vec!["mcpm-server", "node", "config"]),
            (Program::McpmTools, vec!["mcpm-tools", "node", "config"]),
        ] {
            let argv = |rest: &[&'static str]| {
                prefix
                    .iter()
                    .copied()
                    .chain(rest.iter().copied())
                    .collect::<Vec<_>>()
            };
            for ok in [
                vec![],
                vec!["conf"],
                vec!["default", "show", "--tsv", "-H"],
                vec!["node", "get", "proxy.port"],
                vec!["velocity", "set", "bind=0.0.0.0:25577", "--create"],
                vec!["validate", "--all", "--json"],
            ] {
                assert!(
                    parse(program, &argv(&ok)).is_ok(),
                    "expected {program:?} node config {ok:?} to succeed"
                );
            }
            for rejected in [
                vec!["launch"],
                vec!["launch", "show"],
                vec!["server"],
                vec!["server", "get", "motd"],
                vec!["properties"],
            ] {
                let err = parse(program, &argv(&rejected)).unwrap_err().to_string();
                assert!(
                    err.contains("velocity") && err.contains("show"),
                    "expected {program:?} node config {rejected:?} error to list node targets and subcommands, got: {err}"
                );
            }
        }

        // Help output shows `[CONF]` and `[COMMAND]` in Usage, and single-tree subcommands once.
        let mut mcpm = command(Program::Mcpm, ColorChoice::Never);
        mcpm.build();
        let server_cfg = mcpm
            .find_subcommand_mut("config")
            .expect("mcpm must expose config");
        let cfg_help = server_cfg.render_long_help().to_string();
        assert!(
            cfg_help.contains("Usage: mcpm config [OPTIONS] [CONF] [COMMAND]"),
            "unexpected config usage:\n{cfg_help}"
        );
        assert!(cfg_help.contains("Inspection:"));
        assert!(cfg_help.contains("Editing:"));
        assert!(cfg_help.contains("Output options:"));
        assert!(cfg_help.contains("Config options:"));

        let node_cfg = mcpm
            .find_subcommand_mut("node")
            .expect("mcpm must expose node")
            .find_subcommand_mut("config")
            .expect("mcpm node must expose config");
        let node_cfg_help = node_cfg.render_long_help().to_string();
        assert!(
            node_cfg_help.contains("Usage: mcpm node config [OPTIONS] [CONF] [COMMAND]"),
            "unexpected node config usage:\n{node_cfg_help}"
        );
    }
}
