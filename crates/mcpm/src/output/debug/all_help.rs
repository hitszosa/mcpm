//! Output contract for `debug all-help` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco_rich::rich;

use crate::{
    display::{rich::line, style::OutputStyle},
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

/// Supported output modes for `debug all-help` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// One command node collected in pre-order from the native Clap tree.
#[derive(Debug, Clone)]
pub(crate) struct HelpCommandEntry {
    pub(crate) path: String,
    pub(crate) segments: Vec<String>,
    pub(crate) name: String,
    pub(crate) about: Option<String>,
    pub(crate) aliases: Vec<String>,
    pub(crate) hidden: bool,
    pub(crate) subcommands: Vec<String>,
    pub(crate) help: String,
    pub(crate) help_ansi: Option<String>,
}

/// Unified non-interactive output model for `debug all-help`.
pub(crate) struct Output<'a> {
    pub(crate) program: &'static str,
    pub(crate) version: &'static str,
    pub(crate) commands: &'a [HelpCommandEntry],
}

/// Stable JSON wire specifications for `debug all-help --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `debug all-help --json`.
        pub(crate) struct AllHelp {
            program: String,
            version: String,
            commands: [HelpCommand {
                path: String,
                segments: [String],
                name: String,
                about: Option<String>,
                aliases: [String],
                hidden: bool,
                subcommands: [String],
                help: String,
            }],
        }
    }

    impl JsonOutput for AllHelp {}
}

impl ToJson for Output<'_> {
    type Spec = json::AllHelp;

    fn to_json(&self) -> Self::Spec {
        use json::all_help::HelpCommand;

        json::AllHelp {
            program: self.program.to_owned(),
            version: self.version.to_owned(),
            commands: self
                .commands
                .iter()
                .map(|entry| HelpCommand {
                    path: entry.path.clone(),
                    segments: entry.segments.clone(),
                    name: entry.name.clone(),
                    about: entry.about.clone(),
                    aliases: entry.aliases.clone(),
                    hidden: entry.hidden,
                    subcommands: entry.subcommands.clone(),
                    help: entry.help.clone(),
                })
                .collect(),
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Plain => {
                for entry in self.commands {
                    writeln!(out, "=== {} ===\n", entry.path)?;
                    write!(out, "{}", entry.help)?;
                    writeln!(out)?;
                }
                Ok(())
            }
            ConsoleMode::Interactive => {
                let style = OutputStyle::new();
                for entry in self.commands {
                    let path = &entry.path;
                    writeln!(
                        out,
                        "{}\n",
                        line(&rich!("[=== {path} ===](primary)"), &style)
                    )?;
                    if let Some(ansi) = &entry.help_ansi {
                        write!(out, "{ansi}")?;
                    } else {
                        write!(out, "{}", entry.help)?;
                    }
                    writeln!(out)?;
                }
                Ok(())
            }
        }
    }
}
