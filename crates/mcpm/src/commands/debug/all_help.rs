//! Recursive long-help export from the current executable's native Clap command tree.

use std::io::{self, Write};

use anyhow::{Context, Result};
use clap::{ColorChoice, Command};

use crate::{
    build_info::VERSION,
    cli,
    output::{
        self, ConsoleMode, OutputFormat,
        debug::all_help::{self, HelpCommandEntry},
    },
    program::Program,
};

pub(super) fn run(program: Program) -> Result<()> {
    let format = output::resolve("debug all-help", all_help::MODE)?;
    let colored = format == OutputFormat::Console
        && output::console_mode() == ConsoleMode::Interactive
        && output::stdout_color_enabled();
    let mut command = cli::command(
        program,
        if colored {
            ColorChoice::Always
        } else {
            ColorChoice::Never
        },
    );
    // Build the complete tree once so inherited options, deferred schemas and full
    // invocation paths match the corresponding ordinary --help commands.
    command.build();
    let mut segments = vec![program.name().to_owned()];
    let mut entries = Vec::new();
    collect_help(&mut command, &mut segments, colored, &mut entries);

    let model = all_help::Output {
        program: program.name(),
        version: VERSION,
        commands: &entries,
    };
    let mut stdout = io::stdout().lock();
    output::render_console_json(&mut stdout, &model, format)
        .context("failed to write recursive command help")?;
    stdout
        .flush()
        .context("failed to flush recursive command help")
}

fn collect_help(
    command: &mut Command,
    segments: &mut Vec<String>,
    colored: bool,
    out: &mut Vec<HelpCommandEntry>,
) {
    let rendered = command.render_long_help();
    let help = rendered.to_string();
    let help_ansi = colored.then(|| rendered.ansi().to_string());
    let about = command.get_about().map(|value| value.to_string());
    let aliases = command.get_all_aliases().map(str::to_owned).collect();
    let hidden = command.is_hide_set();
    let subcommands = command
        .get_subcommands()
        .filter(|child| child.get_name() != "help")
        .map(|child| child.get_name().to_owned())
        .collect();
    let name = segments
        .last()
        .cloned()
        .unwrap_or_else(|| command.get_name().to_owned());

    out.push(HelpCommandEntry {
        path: segments.join(" "),
        segments: segments.clone(),
        name,
        about,
        aliases,
        hidden,
        subcommands,
        help,
        help_ansi,
    });

    for child in command.get_subcommands_mut() {
        // Clap's generated `help` route repeats this tree; visit canonical
        // application commands instead of recursing through that synthetic copy.
        if child.get_name() == "help" {
            continue;
        }
        segments.push(child.get_name().to_owned());
        collect_help(child, segments, colored, out);
        segments.pop();
    }
}
