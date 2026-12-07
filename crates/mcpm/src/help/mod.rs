//! Unified Clap help renderer, theme styling, layout assembly, and Rich text support.
//!
//! Commands declare only CLI schemas, grouping metadata, and [`kacco_rich::Rich`] content; this
//! module owns all Clap styles, section headings, grouped subcommand rendering, and help templates.

use std::fmt::Write as _;

use clap::{
    Arg, ArgAction, Command,
    builder::{StyledStr, Styles},
};

// Re-exported Modules

mod rich;
pub(crate) use rich::{Help, inline};

/// Canonical badge marking options or groups supported only on Minecraft Server workspaces.
pub(crate) const SERVER_ONLY_TAG: &str = "[Minecraft Server Only]";

/// Canonical badge marking options or groups supported only on Velocity Node workspaces.
pub(crate) const NODE_ONLY_TAG: &str = "[Velocity Node Only]";

/// Categorized subcommand layout specification: `(section_heading, subcommand_names)`.
pub(crate) type SubcommandGroups = &'static [(&'static str, &'static [&'static str])];

/// Declarative per-command help layout applied through Clap's `Command::defer`.
///
/// Clap stores a single `defer` hook per `Command`, so a flattened `Args` struct and its parent
/// command must not both register `defer`.
#[derive(Default)]
pub(crate) struct Layout {
    subcommand_groups: Option<SubcommandGroups>,
    arg_headings: Option<&'static [&'static str]>,
    footer: Option<StyledStr>,
}

impl Layout {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Renders visible subcommands under named sections while keeping each subcommand's own Clap
    /// metadata (`name` and `about`) as the single source of truth.
    pub(crate) fn subcommands(mut self, groups: SubcommandGroups) -> Self {
        self.subcommand_groups = Some(groups);
        self
    }

    /// Orders argument `help_heading` sections and places `-h`/`--help` under the first heading.
    pub(crate) fn arg_headings(mut self, headings: &'static [&'static str]) -> Self {
        self.arg_headings = Some(headings);
        self
    }

    /// Attaches themed `after_help` sections rendered via [`Help`].
    pub(crate) fn footer(mut self, footer: StyledStr) -> Self {
        self.footer = Some(footer);
        self
    }

    /// Applies the active theme and configured layout to `command`.
    pub(crate) fn apply(self, command: Command) -> Command {
        let mut command = apply_theme(command);
        if let Some(headings) = self.arg_headings {
            command = apply_arg_headings(command, headings);
        }
        if let Some(footer) = self.footer {
            debug_assert!(
                command.get_after_help().is_none() && command.get_after_long_help().is_none(),
                "command {:?} must not set after_help separately when using help::Layout::footer",
                command.get_name()
            );
            command = command.after_help(footer);
        }
        if let Some(groups) = self.subcommand_groups {
            command = apply_subcommand_groups(command, groups);
        }
        command
    }
}

/// Applies the active frontend theme styles to a Clap command tree root.
pub(crate) fn apply_theme(command: Command) -> Command {
    command.styles(styles())
}

fn styles() -> Styles {
    crate::theme::get().clap_styles()
}

fn write_heading(output: &mut StyledStr, styles: &Styles, heading: &str) {
    let header = styles.get_header();
    let heading = heading.trim_end_matches(':');
    let _ = write!(
        output,
        "{}{heading}:{}",
        header.render(),
        header.render_reset()
    );
}

fn apply_arg_headings(command: Command, headings: &[&'static str]) -> Command {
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

fn apply_subcommand_groups(command: Command, groups: SubcommandGroups) -> Command {
    debug_assert!(
        command.get_before_help().is_none() && command.get_before_long_help().is_none(),
        "command {:?} must not set before_help when using help::Layout::subcommands",
        command.get_name()
    );

    let styles = styles();
    let literal_style = styles.get_literal();

    let mut entries: Vec<(&str, String)> = command
        .get_subcommands()
        .filter(|sub| !sub.is_hide_set())
        .map(|sub| {
            let about = sub
                .get_about()
                .map(|about| about.ansi().to_string())
                .unwrap_or_default();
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

    #[cfg(debug_assertions)]
    assert_complete_groups(command.get_name(), &entries, groups);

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
        write_heading(&mut rendered, &styles, heading);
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

    if first_section {
        return command;
    }

    let value_name = command.get_subcommand_value_name().unwrap_or("COMMAND");
    let subcommand_tag = if command.is_subcommand_required_set() {
        format!("<{value_name}>")
    } else {
        format!("[{value_name}]")
    };
    let placeholder = styles.get_placeholder();
    let mut template = StyledStr::new();
    let _ = write!(
        template,
        "{{about-with-newline}}\n{{usage-heading}} {{usage}} {}{subcommand_tag}{}\n\n{{before-help}}{{all-args}}{{after-help}}",
        placeholder.render(),
        placeholder.render_reset()
    );

    command
        .mut_subcommands(|sub| sub.hide(true))
        .before_help(rendered)
        .help_template(template)
}

#[cfg(debug_assertions)]
fn assert_complete_groups(
    command_name: &str,
    entries: &[(&str, String)],
    groups: SubcommandGroups,
) {
    use std::collections::HashSet;

    let actual: HashSet<&str> = entries.iter().map(|(name, _)| *name).collect();
    let mut grouped = HashSet::new();
    for (_, names) in groups {
        for &name in *names {
            debug_assert!(
                grouped.insert(name),
                "duplicate subcommand {name:?} in {command_name:?} HELP_GROUPS"
            );
        }
    }
    debug_assert_eq!(
        grouped, actual,
        "{command_name:?} HELP_GROUPS must match all visible subcommands (including `help` when enabled)"
    );
}
