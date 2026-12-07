//! Shared Clap options and typed parsing for each executable's command root.

use std::ffi::OsString;

use clap::{
    ArgMatches, Args, ColorChoice, CommandFactory, FromArgMatches, Parser,
    builder::{EnumValueParser, TypedValueParser},
    parser::ValueSource,
};

use crate::{commands::Command, program::Program, ssh::SshArgs};

pub(crate) mod mirror;
mod roots;

/// Parses the actual root directly; no synthetic command components enter argv.
pub(crate) fn parse(program: Program, args: Vec<OsString>, color: ColorChoice) -> Invocation {
    let mut command = command(program, color);
    let matches = command
        .try_get_matches_from_mut(args)
        .unwrap_or_else(|error| error.exit());
    let mut invocation = match program {
        Program::Mcpm | Program::McpmServer => parse_root::<roots::ServerRootArgs>(&matches),
        Program::Mcpmc | Program::McpmClient => parse_root::<roots::ClientRootArgs>(&matches),
        Program::McpmTools => parse_root::<roots::ToolsRootArgs>(&matches),
    };
    // Clap validates env values per subcommand before propagating explicit global options.
    if matches.value_source("log_level") != Some(ValueSource::CommandLine)
        && let Some(value) = std::env::var_os("MCPM_LOG_LEVEL")
    {
        let arg = command
            .get_arguments()
            .find(|arg| arg.get_id() == "log_level");
        invocation.common.log_level = Some(
            EnumValueParser::new()
                .parse_ref(&command, arg, &value)
                .unwrap_or_else(|error| error.exit()),
        );
    }
    invocation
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

fn parse_root<R: Root>(matches: &ArgMatches) -> Invocation {
    let cli = Cli::<R>::from_arg_matches(matches).unwrap_or_else(|error| error.exit());
    cli.root.into_invocation(cli.common)
}

#[derive(Parser, Debug)]
#[command(version = crate::build_info::VERSION, long_version = crate::build_info::long_version())]
struct Cli<R: Args> {
    #[command(flatten)]
    common: CommonArgs,
    #[command(flatten)]
    root: R,
}

/// Options shared by every executable and inherited by every command.
#[derive(Args, Debug)]
pub(crate) struct CommonArgs {
    /// Disable TUI interaction, formatting, colors, progress, and hints; otherwise each output stream follows its own TTY status.
    #[arg(long, global = true, help_heading = "Mode options")]
    pub(crate) raw: bool,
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
                    "--no-ui",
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
            assert!(parse(program, &argv(&["launch", "./proxy", "--no-cluster", "-j", "java", "-m", "512M:1G", "-G", "g1", "-p", "25577", "-E", "-Dfoo=1", "-D", "-w", "done", "--wait-timeout", "30s"])).is_ok());
            assert!(parse(program, &argv(&["status", "./proxy", "-d", "--interval", "500ms", "--no-graph", "--no-ui", "-H"])).is_ok());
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
                vec!["launch", "./proxy", "--auth-jar-policy", "local"],
                vec!["launch", "./proxy", "--mirrors", "official"],
                vec!["launch", "./proxy", "--mirror-timeout", "5s"],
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
}
