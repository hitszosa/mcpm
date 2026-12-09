//! Output contract for `debug hello` (`Console` and `JSON`).

use std::io::{self, Write};

use kacco_rich::rich;

use crate::{
    build_info,
    display::{console::ConsoleWriter, rich::block, style::OutputStyle},
    output::{ConsoleMode, ModeSpec, ToConsole, ToJson},
};

/// Supported output modes for `debug hello` (`Console` on TTY and non-TTY; explicit `JSON`).
pub(crate) const MODE: ModeSpec = ModeSpec::console_json();

/// One quick-start section shared between Console and JSON output.
#[derive(Debug, Clone, Copy)]
pub(crate) struct QuickStartSection {
    pub(crate) title: &'static str,
    pub(crate) command: &'static str,
    pub(crate) notes: &'static [&'static str],
}

/// Unified non-interactive output model for `debug hello`.
pub(crate) struct Output {
    pub(crate) version: &'static str,
    pub(crate) channel: &'static str,
    pub(crate) profile: &'static str,
    pub(crate) commit: &'static str,
    pub(crate) unofficial: bool,
    pub(crate) quick_start: &'static [QuickStartSection],
}

impl Output {
    /// Captures the current build identity and canonical quick-start guide.
    pub(crate) fn current() -> Self {
        Self {
            version: build_info::VERSION,
            channel: env!("MCPM_BUILD_CHANNEL"),
            profile: env!("MCPM_BUILD_PROFILE"),
            commit: env!("MCPM_BUILD_COMMIT"),
            unofficial: build_info::is_unofficial_release(),
            quick_start: QUICK_START,
        }
    }

    pub(crate) fn message(&self) -> String {
        format!("Welcome to mcpm {}!", self.version)
    }
}

const QUICK_START: &[QuickStartSection] = &[
    QuickStartSection {
        title: "Create a new Minecraft server",
        command: "mcpm new <PATH>",
        notes: &[
            "Use `mcpm new <PATH> --version 1.20.1` to create a vanilla 1.20.1 server.",
            "Use `mcpm new <PATH> --version 1.20.1 --loader neoforge[:<version>]` to create a 1.20.1 NeoForge server.",
            "Add the `--eula` flag to read and accept the EULA. mcpm cannot accept the EULA on your behalf; you must accept it yourself.",
            "If `<PATH>` is omitted, it defaults to the current working directory.",
            "Run `mcpm new --help` to see more options.",
        ],
    },
    QuickStartSection {
        title: "Migrate from an existing server",
        command: "mcpm init <PATH>",
        notes: &[
            "This command has many options; run `mcpm init --help` to view them.",
            "After migrating, edit `conf.toml` to change mutable settings, and edit `launch.toml` to change launch settings.",
        ],
    },
    QuickStartSection {
        title: "Launch an mcpm server",
        command: "mcpm launch",
        notes: &[
            "Use `mcpm launch` to start the mcpm server with default arguments.",
            "Use `mcpm launch -j <PATH> -m 1G:4G -A <WEBSITE>` to specify the Java path, memory allocation, and authlib-injector authentication URL. These arguments override `conf.toml`.",
            "Run `mcpm launch --help` to see more options.",
        ],
    },
];

/// Stable JSON wire specifications for `debug hello --json`.
pub(crate) mod json {
    use crate::output::json::JsonOutput;

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON object for `debug hello --json`.
        pub(crate) struct Hello {
            message: String,
            version: String,
            channel: String,
            profile: String,
            commit: String,
            unofficial: bool,
            executables: {
                server: String,
                tools: String,
                client: String,
            },
            quick_start: [QuickStartItem {
                title: String,
                command: String,
                notes: [String],
            }],
        }
    }

    impl JsonOutput for Hello {}
}

impl ToJson for Output {
    type Spec = json::Hello;

    fn to_json(&self) -> Self::Spec {
        use json::hello::{Executables, QuickStartItem};

        json::Hello {
            message: self.message(),
            version: self.version.to_owned(),
            channel: self.channel.to_owned(),
            profile: self.profile.to_owned(),
            commit: self.commit.to_owned(),
            unofficial: self.unofficial,
            executables: Executables {
                server: "mcpm".to_owned(),
                tools: "mcpm-tools".to_owned(),
                client: "mcpm-client".to_owned(),
            },
            quick_start: self
                .quick_start
                .iter()
                .map(|section| QuickStartItem {
                    title: section.title.to_owned(),
                    command: section.command.to_owned(),
                    notes: section.notes.iter().map(|note| (*note).to_owned()).collect(),
                })
                .collect(),
        }
    }
}

impl ToConsole for Output {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match mode {
            ConsoleMode::Plain => {
                writeln!(out, "{}", self.message())?;
                writeln!(out)?;
                writeln!(out, "Usage:")?;
                for section in self.quick_start {
                    writeln!(out)?;
                    writeln!(out, "{}: {}", section.title, section.command)?;
                    for note in section.notes {
                        writeln!(out, "  - {note}")?;
                    }
                }
                writeln!(out)?;
                writeln!(
                    out,
                    "Use `mcpm-tools` to access the full toolset, and `mcpm` or `mcpm-server` to invoke mcpm's server management tool."
                )?;
                Ok(())
            }
            ConsoleMode::Interactive => {
                let version = self.version;
                let guide = rich!(
                    "
                    [Welcome to mcpm {version}!](primary)

                    [Usage:](primary)

                    [Create a new Minecraft server with](important) `mcpm new <PATH>`

                    - Use `mcpm new <PATH> --version 1.20.1` to create a vanilla 1.20.1 server.
                    - Use `mcpm new <PATH> --version 1.20.1 --loader neoforge[:<version>]` to create a 1.20.1 NeoForge server.
                    - Add the `--eula` flag to read and accept the EULA. mcpm cannot accept the EULA on your behalf; you must accept it [yourself](important).
                    - If `<PATH>` is omitted, it defaults to the current working directory.
                    - Run `mcpm new --help` to see more options.

                    [Migrate from an existing server with](important) `mcpm init <PATH>`

                    - This command has many options; run `mcpm init --help` to view them.
                    - After migrating, edit `conf.toml` to change mutable settings, and edit `launch.toml` to change launch settings.

                    [Launch an mcpm server with](important) `mcpm launch`

                    - Use `mcpm launch` to start the mcpm server with default arguments.
                    - Use `mcpm launch -j <PATH> -m 1G:4G -A <WEBSITE>` to specify the Java path, memory allocation, and authlib-injector authentication URL. These arguments override `conf.toml`.
                    - Run `mcpm launch --help` to see more options.

                    Use `mcpm-tools` to access the full toolset, and `mcpm` or `mcpm-server` to invoke mcpm's server management tool.
                    "
                );
                let mut console = ConsoleWriter::new(out);
                block(&mut console, &guide, &OutputStyle::new())
            }
        }
    }
}
