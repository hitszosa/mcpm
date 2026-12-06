//! Native Clap help ordering, categorized subcommand presentation and Rich help rendering.

use std::fmt::Write as _;

use clap::{Arg, ArgAction, Command, builder::StyledStr};

// Re-exported Modules

mod rich;
pub(crate) use rich::{Help, inline};

/// Canonical badge marking options or groups supported only on Minecraft Server workspaces.
pub(crate) const SERVER_ONLY_TAG: &str = "[Minecraft Server Only]";

/// Canonical badge marking options or groups supported only on Velocity Node workspaces.
pub(crate) const NODE_ONLY_TAG: &str = "[Velocity Node Only]";

/// Run through `Command::defer`, before Clap builds its argument lookup tables.
/// Argument definitions and Clap's own help rendering remain authoritative.
pub(crate) fn grouped(command: Command, headings: &[&'static str]) -> Command {
    let command = command.disable_help_flag(true).arg(
        Arg::new("help")
            .short('h')
            .long("help")
            .action(ArgAction::Help)
            .help("Print help")
            .long_help("Print help (see a summary with '-h')")
            .help_heading(headings.first().copied()),
    );
    let mut args: Vec<_> = command.get_arguments().cloned().collect();
    args.sort_by_key(|arg| {
        headings
            .iter()
            .position(|heading| Some(*heading) == arg.get_help_heading())
            .unwrap_or(headings.len())
    });
    let mut args = args.into_iter();
    command.mut_args(|_| args.next().expect("one ordered entry per argument"))
}

/// Renders a command's subcommands into named sections while keeping each subcommand's own Clap
/// metadata (`name` and `about`) as the single source of truth.
pub(crate) fn grouped_subcommands(
    command: Command,
    groups: &[(&'static str, &[&'static str])],
) -> Command {
    let styles = command.get_styles().clone();
    let header_style = styles.get_header();
    let literal_style = styles.get_literal();

    let mut entries: Vec<(&str, String)> = command
        .get_subcommands()
        .filter(|sub| !sub.is_hide_set())
        .map(|sub| {
            let about = sub.get_about().map(ToString::to_string).unwrap_or_default();
            (sub.get_name(), about)
        })
        .collect();
    if !command.is_disable_help_subcommand_set() && !entries.iter().any(|(name, _)| *name == "help")
    {
        entries.push((
            "help",
            "Print this message or the help of the given subcommand(s)".into(),
        ));
    }

    let max_width = entries
        .iter()
        .map(|(name, _)| name.len())
        .max()
        .unwrap_or(0);

    let mut rendered = StyledStr::new();
    let mut first_section = true;
    for (heading, names) in groups {
        let section_entries: Vec<_> = names
            .iter()
            .filter_map(|target| entries.iter().find(|(name, _)| name == target))
            .collect();
        if section_entries.is_empty() {
            continue;
        }
        if !first_section {
            rendered.push_str("\n\n");
        }
        first_section = false;
        let _ = write!(
            rendered,
            "{}{heading}:{}",
            header_style.render(),
            header_style.render_reset()
        );
        for (name, about) in section_entries {
            let padding = max_width - name.len() + 2;
            let _ = write!(
                rendered,
                "\n  {}{name}{}",
                literal_style.render(),
                literal_style.render_reset()
            );
            if !about.is_empty() {
                for _ in 0..padding {
                    rendered.push_str(" ");
                }
                rendered.push_str(about);
            }
        }
    }

    let placeholder = styles.get_placeholder();
    let template = format!(
        "{{before-help}}{{about-with-newline}}\n{{usage-heading}} {{usage}} {}<COMMAND>{}{{after-help}}\n\n{{all-args}}",
        placeholder.render(),
        placeholder.render_reset()
    );
    command
        .mut_subcommands(|sub| sub.hide(true))
        .after_help(rendered)
        .help_template(template)
}
